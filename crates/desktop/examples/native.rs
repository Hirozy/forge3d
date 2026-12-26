//! Exercise the real system webview and Tauri context in an isolated profile.
//! The test runner supplies a new HOME/USERPROFILE, --root and the desktop executable.
use forge3d::{builder, ipc::Session};
use forge3d_core::config;
use std::{fs, path::PathBuf, thread, time::Duration};
use tauri::{WebviewWindowBuilder, webview::PageLoadEvent};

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
            .starts_with("forge3d-native-")
    );
    fs::create_dir(&root).unwrap();
    let model = root.join("034.Print");
    fs::create_dir_all(model.join("assets")).unwrap();
    fs::write(model.join("model.yaml"), "cover: assets/photo.png\n").unwrap();
    fs::write(
        model.join("assets/photo.png"),
        [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 4, 0, 0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 248, 15,
            0, 1, 5, 1, 1, 39, 24, 227, 102, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
        ],
    )
    .unwrap();
    if home.join("clip.mp4").is_file() {
        fs::copy(home.join("clip.mp4"), model.join("assets/clip.mp4")).unwrap();
    }
    let mut context = tauri::generate_context!();
    context.config_mut().identifier = "com.hirozy.forge3d.smoke".into();
    let config = context.config_mut().app.windows.remove(0);
    let app = builder(Session::new(Ok(root), executable))
        .on_page_load(|view, load| {
            if load.event() == PageLoadEvent::Finished {
                view.eval(include_str!("native.js")).unwrap();
            }
        })
        .setup(move |app| {
            let window = WebviewWindowBuilder::from_config(app, &config)?
                .incognito(true)
                .data_directory(home.join("data"))
                .build()?;
            let handle = app.handle().clone();
            thread::spawn(move || {
                for _ in 0..100 {
                    thread::sleep(Duration::from_millis(200));
                    let app = handle.clone();
                    window
                        .eval_with_callback("window.smokeResult || ''", move |answer| {
                            if answer.contains("PASS") {
                                println!("{answer}");
                                app.exit(0);
                            } else if answer.contains("FAIL") {
                                eprintln!("{answer}");
                                app.exit(1);
                            }
                        })
                        .unwrap();
                }
                eprintln!("Timed out waiting for the desktop UI");
                handle.exit(1);
            });
            Ok(())
        })
        .build(context)
        .unwrap();
    std::process::exit(app.run_return(|_, _| {}));
}
