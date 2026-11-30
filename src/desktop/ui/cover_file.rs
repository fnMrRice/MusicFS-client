use std::path::PathBuf;

#[cfg(windows)]
pub(crate) fn pick_cover_file() -> Result<Option<PathBuf>, String> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let filter: Vec<u16> = "JPEG, PNG, WebP\0*.jpg;*.jpeg;*.png;*.webp\0\0"
        .encode_utf16()
        .collect();
    let mut buffer = vec![0u16; 32768];
    let mut options = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // 选择器只在同步调用期间读取筛选器并写入已分配的路径缓冲区。
    if unsafe { GetOpenFileNameW(&mut options) } == 0 {
        let code = unsafe { CommDlgExtendedError() };
        return if code == 0 {
            Ok(None)
        } else {
            Err(format!("Could not open image picker ({code})."))
        };
    }
    let end = buffer
        .iter()
        .position(|&ch| ch == 0)
        .ok_or("Invalid image path.")?;
    Ok(Some(PathBuf::from(OsString::from_wide(&buffer[..end]))))
}

#[cfg(not(windows))]
pub(crate) fn pick_cover_file() -> Result<Option<PathBuf>, String> {
    use std::{ffi::OsString, io::ErrorKind, os::unix::ffi::OsStringExt, process::Command};
    #[cfg(target_os = "macos")]
    let pickers: &[(&str, &[&str])] = &[("osascript", &["-e",
        "try\nreturn POSIX path of (choose file of type {\"public.jpeg\", \"public.png\", \"org.webmproject.webp\"})\non error number -128\nreturn \"\"\nend try"])];
    #[cfg(not(target_os = "macos"))]
    let pickers: &[(&str, &[&str])] = &[
        (
            "zenity",
            &[
                "--file-selection",
                "--file-filter=*.png *.jpg *.jpeg *.webp *.PNG *.JPG *.JPEG *.WEBP",
            ],
        ),
        (
            "kdialog",
            &[
                "--getopenfilename",
                ".",
                "*.png *.jpg *.jpeg *.webp *.PNG *.JPG *.JPEG *.WEBP",
            ],
        ),
    ];
    for &(command, args) in pickers {
        match Command::new(command).args(args).output() {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
            Ok(output) if output.status.success() => {
                let mut path = output.stdout;
                if path.last() == Some(&b'\n') {
                    path.pop();
                }
                return Ok((!path.is_empty()).then(|| PathBuf::from(OsString::from_vec(path))));
            }
            Ok(output) if output.status.code() == Some(1) => return Ok(None),
            Ok(_) => return Err("The system image picker failed.".into()),
        }
    }
    Err("No system image picker is available. Drag an image into the cover field.".into())
}
