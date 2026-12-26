//! Development-only stdio harness for Playwright. Not linked into the app.
use forge3d::{
    ipc::{Host, Picker, Session},
    media,
};
use forge3d_core::{Result, config};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead},
    path::PathBuf,
};
use tauri::http::Request;

struct TestHost {
    files: Vec<PathBuf>,
    home: PathBuf,
}

impl Host for TestHost {
    fn choose_root(&self) -> Result<Option<PathBuf>> {
        Ok(None)
    }
    fn pick(&self, _: Picker) -> Result<Vec<PathBuf>> {
        Ok(self.files.clone())
    }
    fn save(&self, name: &str) -> Result<Option<PathBuf>> {
        Ok(Some(self.home.join("exports").join(name)))
    }
    fn open_url(&self, _: &str) -> Result<()> {
        panic!("Unexpected external link")
    }
    fn progress(&self, id: &str, percent: u8) {
        println!("{}", json!({"progress":{"id":id,"percent":percent}}));
    }
}

fn handle(state: &mut Session, host: &mut TestHost, input: Value) -> Result<Value> {
    if let Some(url) = input["media"].as_str() {
        let mut request = Request::get(url);
        if let Some(range) = input["range"].as_str() {
            request = request.header("Range", range);
        }
        let r = media::respond(&state.resources, request.body(Vec::new()).unwrap());
        let headers: std::collections::BTreeMap<_, _> = r
            .headers()
            .iter()
            .map(|(k, v)| (k.as_str(), v.to_str().unwrap()))
            .collect();
        return Ok(json!({"headers":headers,"status":r.status().as_u16(),"body":r.body()}));
    }
    if let Some(files) = input.get("files") {
        host.files = serde_json::from_value(files.clone())?;
        assert!(host.files.iter().all(|f| {
            f.canonicalize()
                .unwrap()
                .starts_with(host.home.canonicalize().unwrap())
        }));
        if input["drop"] == true {
            return Ok(json!(
                state
                    .handle_drop(host.files.clone())
                    .expect("no active picker")
            ));
        }
    }
    let request = &input["request"];
    assert!(!matches!(request["op"].as_str(), Some("trash" | "reveal")));
    state.run(
        host,
        serde_json::from_value(request.clone())?,
        input["locale"] == "zh-CN",
    )
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    assert_eq!(args.next().unwrap(), "--root");
    let root = PathBuf::from(args.next().unwrap());
    let executable = PathBuf::from(args.next().unwrap());
    let home = config::home().unwrap();
    assert_eq!(root, home.join("models"));
    assert!(
        home.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("forge3d-smoke-")
    );
    let mut host = TestHost {
        files: vec![],
        home,
    };
    let mut state = Session::new(Ok(root), executable);
    for line in io::stdin().lock().lines() {
        let input: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let output = match handle(&mut state, &mut host, input) {
            Ok(result) => json!({"result":result}),
            Err(error) => json!({"error":error}),
        };
        println!("{output}");
    }
}
