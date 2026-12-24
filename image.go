package main

import (
	"archive/zip"
	"encoding/xml"
	"io"
	"io/fs"
	"net/http"
	"os"
	"regexp"
	"slices"
	"strconv"
	"strings"
)

const maxImageBytes = 16 << 20

// Scan only entry names and the XML header, never meshes or G-code.
type projectInfo struct {
	plates        []int
	pictures      int
	hasCover      bool
	title, author string
}

type archiveImages struct {
	covers   []*zip.File
	pictures []*zip.File
	plates   map[int]*zip.File
}

var plateName = regexp.MustCompile(`(?i)^metadata/plate_([1-9][0-9]{0,5})\.png$`)

func archivePreviews(z *zip.Reader) archiveImages {
	// The order of entries and even the relationship pointing at the
	// middle thumbnail can change when Bambu Studio saves a working copy.
	var middle, small, pictures []*zip.File
	plates := make(map[int]*zip.File)
	for _, entry := range z.File {
		if entry.UncompressedSize64 == 0 || entry.UncompressedSize64 > maxImageBytes {
			continue
		}
		name := strings.ToLower(entry.Name)
		switch {
		case name == "auxiliaries/.thumbnails/thumbnail_middle.png":
			middle = append(middle, entry)
		case strings.HasPrefix(name, "auxiliaries/model pictures/") && fs.ValidPath(name) && fileGroup(name) == "image":
			pictures = append(pictures, entry)
		case name == "auxiliaries/.thumbnails/thumbnail_3mf.png" || name == "auxiliaries/.thumbnails/thumbnail_small.png" || name == "metadata/thumbnail.png":
			small = append(small, entry)
		default:
			if match := plateName.FindStringSubmatch(name); match != nil {
				n, _ := strconv.Atoi(match[1])
				plates[n] = entry
			}
		}
	}
	// Saving the project can reorder the ZIP. Only include author photos
	// (Profile Pictures often duplicates them), in stable filename order.
	slices.SortFunc(pictures, func(a, b *zip.File) int { return strings.Compare(a.Name, b.Name) })
	return archiveImages{covers: slices.Concat(middle, pictures, small), pictures: pictures, plates: plates}
}

func readProject(f *os.File, size int64) (projectInfo, error) {
	zipReader, err := zip.NewReader(f, size)
	if err != nil {
		return projectInfo{}, err
	}
	previews := archivePreviews(zipReader)
	info := projectInfo{hasCover: len(previews.covers) > 0, pictures: len(previews.pictures)}
	for id := range previews.plates {
		info.plates = append(info.plates, id)
	}
	slices.Sort(info.plates)
	var model *zip.File
	for _, entry := range zipReader.File {
		if strings.EqualFold(entry.Name, "3D/3dmodel.model") {
			model = entry
			break
		}
		if model == nil && strings.HasSuffix(strings.ToLower(entry.Name), ".model") {
			model = entry
		}
	}
	if model == nil {
		return info, fail("IO_ERROR", "The project has no .model file.", "工程中缺少 .model 文件")
	}
	r, err := model.Open()
	if err != nil {
		return info, err
	}
	defer r.Close()
	readProjectXML(io.LimitReader(r, 1<<20), &info)
	return info, nil
}

func readProjectXML(r io.Reader, info *projectInfo) {
	d := xml.NewDecoder(r)
	for {
		t, err := d.Token()
		if err != nil {
			return
		}
		start, ok := t.(xml.StartElement)
		if !ok {
			continue
		}
		switch start.Name.Local {
		case "resources", "build":
			return
		case "metadata":
			for _, attr := range start.Attr {
				if attr.Name.Local != "name" {
					continue
				}
				var value string
				switch strings.ToLower(attr.Value) {
				case "title", "designer", "author", "creator":
					if d.DecodeElement(&value, &start) != nil {
						return
					}
					if len(value) > 4096 {
						continue
					}
					value = strings.TrimSpace(value)
					if strings.EqualFold(attr.Value, "title") {
						info.title = value
					} else if info.author == "" || strings.EqualFold(attr.Value, "designer") {
						info.author = value
					}
				}
			}
		}
	}
}

// Reopen via os.Root even if the entry came from a trusted scan. Finder may
// have moved or replaced a file, directory, or symlink since the last poll.
func openModelFile(root string, m *Model, f *File) (*os.File, error) {
	if m == nil || f == nil || !modelDirPattern.MatchString(m.Dir) || fileGroup(f.Path) != f.Group || f.Group == "" {
		return nil, fail("INVALID_PATH", "Invalid file path.", "无效的文件路径")
	}
	dir, err := modelDir(root, m)
	if err != nil {
		return nil, err
	}
	defer dir.Close()
	if _, err := actionFile(dir, m, f.Path); err != nil {
		return nil, err
	}
	return dir.Open(f.Path)
}

func OpenAsset(root string, m *Model, f *File) (*os.File, error) {
	if f == nil || (f.Group != "image" && f.Group != "video") {
		return nil, fail("INVALID_PATH", "Choose an image or video attachment.", "请选择图片或视频附件")
	}
	return openModelFile(root, m, f)
}

func readImageData(r io.Reader) ([]byte, string, error) {
	data, err := io.ReadAll(io.LimitReader(r, maxImageBytes+1))
	if err != nil {
		return nil, "", err
	}
	if len(data) > maxImageBytes {
		return nil, "", fail("IO_ERROR", "The preview exceeds the size limit.", "预览图超过大小限制")
	}
	mime := http.DetectContentType(data)
	switch mime {
	case "image/jpeg", "image/png", "image/webp", "image/gif", "image/bmp":
		return data, mime, nil
	}
	return nil, "", fail("IO_ERROR", "Unsupported image format.", "不支持的图片格式")
}

// Only covers fall back to another picture. An explicit photo or plate
// selection must never silently return an unrelated image.
func (a archiveImages) candidates(kind string, number int) []*zip.File {
	if kind == "picture" {
		if number < 1 || number > len(a.pictures) {
			return nil
		}
		return a.pictures[number-1 : number]
	}
	var entries []*zip.File
	if kind == "cover" {
		entries = a.covers[:min(3, len(a.covers))]
		number = 0
	}
	if number == 0 {
		for n := range a.plates {
			if number == 0 || n < number {
				number = n
			}
		}
	}
	if entry := a.plates[number]; entry != nil {
		entries = append(entries, entry)
	}
	return entries
}

// Image serves only the selected local attachment or a recognized 3MF image.
// The archive is never extracted to disk and no ZIP path is supplied by users.
func Image(root string, m *Model, f *File, kind string, plate int) ([]byte, string, error) {
	projectImage := kind == "cover" || kind == "plate" || kind == "picture"
	if f == nil || !((kind == "asset" && f.Group == "image") || (projectImage && f.Project())) {
		return nil, "", fail("INVALID_PATH", "Unsupported preview type.", "不支持的预览类型")
	}
	src, err := openModelFile(root, m, f)
	if err != nil {
		return nil, "", err
	}
	defer src.Close()
	if kind == "asset" {
		return readImageData(src)
	}
	st, err := src.Stat()
	if err != nil {
		return nil, "", err
	}
	z, err := zip.NewReader(src, st.Size())
	if err != nil {
		return nil, "", fail("NOT_FOUND", "No preview is available for this project.", "工程暂无预览图")
	}
	for _, entry := range archivePreviews(z).candidates(kind, plate) {
		r, err := entry.Open()
		if err != nil {
			continue
		}
		data, mime, err := readImageData(r)
		r.Close()
		if err == nil {
			return data, mime, nil
		}
	}
	return nil, "", fail("NOT_FOUND", "No preview is available for %s.", "%s 无可用预览图", f.Path)
}
