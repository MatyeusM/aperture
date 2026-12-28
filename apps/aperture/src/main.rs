//! Aperture launcher. FileManager1 requests use directory-only navigation.
use aperture_ui::Startup;
use std::path::PathBuf;

fn request(mut args: impl Iterator<Item = PathBuf>) -> Result<Startup, &'static str> {
    let Some(first) = args.next() else {
        return Ok(Startup::Open(None));
    };
    match first.to_str() {
        Some("--folder") => Ok(Startup::Folder(args.next().ok_or("Missing directory")?)),
        Some("--select" | "--properties") => {
            let items: Vec<_> = args
                .map(|path| std::path::absolute(path).map_err(|_| "Invalid path"))
                .collect::<Result<_, _>>()?;
            let first_item = items.first().ok_or("Missing item")?;
            let folder = first_item.parent().unwrap_or(first_item).to_owned();
            if items
                .iter()
                .any(|path| path.parent().unwrap_or(path) != folder)
            {
                return Err("Select items in one folder at a time");
            }
            Ok(Startup::Reveal {
                folder,
                items,
                properties: first.as_os_str() == "--properties",
            })
        }
        Some("--") => Ok(Startup::Open(args.next())),
        _ => Ok(Startup::Open(Some(first))),
    }
}

fn main() {
    let request =
        request(std::env::args_os().skip(1).map(PathBuf::from)).unwrap_or_else(|message| {
            eprintln!("Aperture: {message}");
            std::process::exit(2);
        });
    if let Err(error) = aperture_ui::run_request(request) {
        eprintln!("Aperture: {error}");
        std::process::exit(1);
    }
}
