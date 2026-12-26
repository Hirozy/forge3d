//! Read-only resources for the embedded WebView. A URL identifies a library
//! entry or product, never an absolute path or an arbitrary file on disk.
use crate::ipc::Resources;
use forge3d_core::{Result, filaments, image};
use serde::Deserialize;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    ops::Range,
    path::Path,
};
use tauri::http::{Method, Request, Response, StatusCode, header};
use uuid::Uuid;

type Reply = Response<Vec<u8>>;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Query {
    number: String,
    path: String,
    kind: String,
    plate: usize,
    id: String,
    index: usize,
    #[serde(rename = "v")]
    _version: String,
}

fn empty(status: StatusCode) -> Reply {
    Response::builder().status(status).body(Vec::new()).unwrap()
}

pub fn respond(resources: &Resources, request: Request<Vec<u8>>) -> Reply {
    let mut response = match resource(resources, &request) {
        Ok(response) => response,
        Err(error) => empty(match error.code.as_str() {
            "INVALID_PATH" | "INVALID_ARGUMENT" => StatusCode::BAD_REQUEST,
            _ => StatusCode::NOT_FOUND,
        }),
    };
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    response
}

fn resource(resources: &Resources, request: &Request<Vec<u8>>) -> Result<Reply> {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return Ok(empty(StatusCode::METHOD_NOT_ALLOWED));
    }
    let uri = request.uri();
    // WebView2 can present the mapped localhost URL or the original URI.
    if !matches!(
        (uri.scheme_str(), uri.authority().map(|a| a.as_str())),
        (Some("forge-media"), Some("localhost"))
            | (Some("http" | "https"), Some("forge-media.localhost"))
    ) {
        return Ok(empty(StatusCode::FORBIDDEN));
    }
    let Ok(query) = serde_urlencoded::from_str::<Query>(uri.query().unwrap_or_default()) else {
        return Ok(empty(StatusCode::BAD_REQUEST));
    };
    let library = &resources.library;
    if library.root.is_empty() {
        return Ok(empty(StatusCode::NOT_FOUND));
    }
    let root = Path::new(&library.root);
    let head = request.method() == Method::HEAD;
    let (bytes, mime) = match uri.path() {
        "/picked" => {
            let (bytes, mime) = resources.sample(&query.id)?.into_parts();
            (bytes, mime.to_owned())
        }
        "/sample" => {
            let target = filaments::Target::Product(query.id);
            let (bytes, mime) = filaments::image(root, target, query.index)?;
            (bytes, mime.to_owned())
        }
        "/image" | "/video" => {
            let model = library.find(&query.number)?;
            let entry = model.find(&query.path)?;
            if uri.path() == "/video" {
                if entry.group != "video" {
                    return Ok(empty(StatusCode::BAD_REQUEST));
                }
                let file = image::open_asset(root, model, entry)?;
                let mime = mime_guess::from_path(&entry.path).first_or_octet_stream();
                return video(file, mime.as_ref(), request);
            }
            image::image(root, model, entry, &query.kind, query.plate)?
        }
        _ => return Ok(empty(StatusCode::NOT_FOUND)),
    };
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_LENGTH, bytes.len())
        .body(if head { Vec::new() } else { bytes })
        .unwrap())
}

// Tauri delivers the entire response in one buffer. Bound each response,
// including open-ended requests, and advertise the actual end for the next seek.
const WINDOW: u64 = 2 << 20;

fn ranges(value: &str, size: u64) -> Option<Vec<Range<u64>>> {
    let mut ranges = Vec::new();
    let mut remaining = WINDOW.min(size);
    for (i, part) in value.strip_prefix("bytes=")?.split(',').enumerate() {
        if i >= 16 {
            return None;
        }
        let (start, end) = part.trim().split_once('-')?;
        let range = if start.is_empty() {
            size.saturating_sub(end.parse().ok()?)..size
        } else {
            let first = start.parse::<u64>().ok()?;
            let stop = if end.is_empty() {
                size
            } else {
                let last = end.parse::<u64>().ok()?;
                if last < first {
                    return None;
                }
                last.saturating_add(1).min(size)
            };
            first..stop
        };
        // Ignore unsatisfiable members if another range is usable.
        if !range.is_empty() && remaining > 0 {
            let len = remaining.min(range.end - range.start);
            remaining -= len;
            ranges.push(range.start..range.start + len);
        }
    }
    (!ranges.is_empty()).then_some(ranges)
}

fn append(file: &mut File, body: &mut Vec<u8>, range: &Range<u64>) -> std::io::Result<()> {
    file.seek(SeekFrom::Start(range.start))?;
    let offset = body.len();
    body.resize(offset + (range.end - range.start) as usize, 0);
    file.read_exact(&mut body[offset..])
}

fn video(mut file: File, mime: &str, request: &Request<Vec<u8>>) -> Result<Reply> {
    let size = file.metadata()?.len();
    let mut reply = Response::builder().header(header::ACCEPT_RANGES, "bytes");
    if request.method() == Method::HEAD {
        return Ok(reply
            .header(header::CONTENT_TYPE, mime)
            .header(header::CONTENT_LENGTH, size)
            .body(Vec::new())
            .unwrap());
    }

    let mut body = Vec::new();
    let selections = match request.headers().get(header::RANGE) {
        Some(value) => {
            let Some(parts) = value.to_str().ok().and_then(|v| ranges(v, size)) else {
                return Ok(reply
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                    .body(body)
                    .unwrap());
            };
            parts
        }
        None if size > WINDOW => std::iter::once(0..WINDOW).collect(),
        None => Vec::new(),
    };
    if !selections.is_empty() {
        reply = reply.status(StatusCode::PARTIAL_CONTENT);
    }
    let positions = |r: &Range<u64>| format!("bytes {}-{}/{size}", r.start, r.end - 1);
    let content_type = match selections.as_slice() {
        [] => {
            append(&mut file, &mut body, &(0..size))?;
            mime.to_owned()
        }
        [range] => {
            reply = reply.header(header::CONTENT_RANGE, positions(range));
            append(&mut file, &mut body, range)?;
            mime.to_owned()
        }
        parts => {
            let boundary = Uuid::new_v4().simple();
            for range in parts {
                write!(
                    body,
                    "--{boundary}\r\nContent-Type: {mime}\r\nContent-Range: {}\r\n\r\n",
                    positions(range)
                )?;
                append(&mut file, &mut body, range)?;
                body.extend_from_slice(b"\r\n");
            }
            write!(body, "--{boundary}--\r\n")?;
            format!("multipart/byteranges; boundary={boundary}")
        }
    };
    Ok(reply
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, body.len())
        .body(body)
        .unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use forge3d_core::scan;
    use serde_json::{from_value, json, to_value};
    use std::fs;
    use tempfile::TempDir;

    const PIXEL: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4,
        0, 0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 248, 15, 0, 1, 5,
        1, 1, 39, 24, 227, 102, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    const CLIP: &str = "forge-media://localhost/video?number=034&path=assets%2Fclip.mp4";

    fn fixture() -> (TempDir, Resources) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("034.Print/assets");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("clip.mp4"), b"abcdefghij").unwrap();
        fs::write(dir.join("A + 1#.png"), PIXEL).unwrap();
        fs::write(dir.join("guide.pdf"), b"doc").unwrap();
        let library = scan::scan(tmp.path(), false).unwrap();
        let mut resources = Resources::default();
        resources.library = library.into();
        (tmp, resources)
    }

    #[test]
    fn media_only_resolves_registered_entries_of_the_correct_kind() {
        let (tmp, library) = fixture();
        let read = |uri: &str| respond(&library, Request::get(uri).body(vec![]).unwrap());
        let uri = "http://forge-media.localhost/image?number=034&path=assets%2FA+%2B+1%23.png&kind=asset&plate=0&v=1";
        let r = read(uri);
        assert_eq!(r.status(), 200);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(r.body(), PIXEL);
        assert_eq!(read(&uri.replace("034", "34")).status(), 404);
        assert_eq!(read(&uri.replace("plate=0", "plate=invalid")).status(), 400);
        assert_eq!(read(&uri.replace("image?", "video?")).status(), 400);
        assert_eq!(read(&uri.replace("kind=asset", "kind=plate")).status(), 400);
        assert_eq!(read(&uri.replace(".localhost", ".test")).status(), 403);
        assert_eq!(read(&CLIP.replace("clip.mp4", "guide.pdf")).status(), 400);
        fs::write(tmp.path().join("secret.mp4"), b"unlisted").unwrap();
        assert_eq!(
            read(&CLIP.replace("assets%2Fclip", "..%2Fsecret")).status(),
            404
        );
        let post = Request::post(CLIP).body(vec![]).unwrap();
        assert_eq!(respond(&library, post).status(), 405);
        #[cfg(unix)]
        {
            let file = tmp.path().join("034.Print/assets/clip.mp4");
            fs::remove_file(&file).unwrap();
            std::os::unix::fs::symlink(tmp.path().join("secret.mp4"), file).unwrap();
            assert!(!read(CLIP).status().is_success());
        }
    }

    #[test]
    fn sample_uses_the_product_gallery_and_index() {
        let (tmp, library) = fixture();
        let input = from_value(json!({
            "brand":"Demo", "material":"PLA", "color":"Blue", "quantity":1, "revision":"missing"
        }))
        .unwrap();
        let images =
            filaments::sample::batch(vec![PIXEL.to_vec()], false, filaments::sample::from_bytes)
                .unwrap();
        let result = to_value(filaments::add(tmp.path(), input, images).unwrap()).unwrap();
        let id = result["products"][0]["product_id"].as_str().unwrap();
        let read = |index| {
            let uri = format!("forge-media://localhost/sample?id={id}&index={index}&v=1");
            respond(&library, Request::get(uri).body(vec![]).unwrap())
        };
        assert_eq!(read(0).body(), PIXEL);
        assert_eq!(read(1).status(), 404);
    }

    #[test]
    fn video_supports_probes_seeks_and_multiple_ranges() {
        let (_tmp, library) = fixture();
        let read = |range: &str| {
            let req = Request::get(CLIP)
                .header(header::RANGE, range)
                .body(vec![])
                .unwrap();
            respond(&library, req)
        };
        for (value, expected, positions) in [
            ("bytes=0-1", "ab", "0-1"),
            ("bytes=-2", "ij", "8-9"),
            ("bytes=5-", "fghij", "5-9"),
            ("bytes=8-999, 20-", "ij", "8-9"),
        ] {
            let response = read(value);
            assert_eq!(response.status(), 206);
            assert_eq!(response.body(), expected.as_bytes());
            let h = response.headers();
            assert_eq!(h[header::CONTENT_TYPE], "video/mp4");
            assert_eq!(h[header::CONTENT_LENGTH], expected.len().to_string());
            assert_eq!(h[header::CONTENT_RANGE], format!("bytes {positions}/10"));
            assert_eq!(h[header::ACCEPT_RANGES], "bytes");
        }
        for value in ["bytes=10-", "bytes=5-3", "bytes=-0", "bytes=bogus"] {
            let response = read(value);
            assert_eq!(response.status(), 416);
            assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes */10");
        }
        let response = read("bytes=4-5, 0-1, 20-, -2");
        let h = response.headers();
        assert_eq!(response.status(), 206);
        assert_eq!(h[header::CONTENT_LENGTH], response.body().len().to_string());
        assert!(!h.contains_key(header::CONTENT_RANGE));
        let boundary = h[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .strip_prefix("multipart/byteranges; boundary=")
            .unwrap();
        let mut expected = String::new();
        for (positions, bytes) in [("4-5", "ef"), ("0-1", "ab"), ("8-9", "ij")] {
            expected.push_str(&format!(
                "--{boundary}\r\nContent-Type: video/mp4\r\nContent-Range: bytes {positions}/10\r\n\r\n{bytes}\r\n"
            ));
        }
        expected.push_str(&format!("--{boundary}--\r\n"));
        assert_eq!(response.body(), expected.as_bytes());
    }

    #[test]
    fn large_video_is_not_buffered_in_full() {
        let (tmp, library) = fixture();
        let size = 3 * WINDOW + 1;
        File::create(tmp.path().join("034.Print/assets/clip.mp4"))
            .unwrap()
            .set_len(size)
            .unwrap();
        let read = |builder: tauri::http::request::Builder| {
            respond(&library, builder.body(Vec::new()).unwrap())
        };
        let head = read(Request::head(CLIP));
        assert_eq!(head.headers()[header::CONTENT_LENGTH], size.to_string());
        assert!(head.body().is_empty());
        for start in [0, WINDOW, 2 * WINDOW] {
            let request = if start == 0 {
                Request::get(CLIP)
            } else {
                Request::get(CLIP).header(header::RANGE, format!("bytes={start}-"))
            };
            let reply = read(request);
            assert_eq!(reply.status(), 206);
            assert_eq!(
                reply.headers()[header::CONTENT_RANGE],
                format!("bytes {start}-{}/{size}", start + WINDOW - 1)
            );
            assert_eq!(reply.body().len() as u64, WINDOW);
        }
    }
}
