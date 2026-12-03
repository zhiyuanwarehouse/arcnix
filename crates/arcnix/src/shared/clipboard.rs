#[cfg(windows)]
pub fn copy(text: &str) -> anyhow::Result<()> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    anyhow::ensure!(!text.contains('\0'), "Path contains a NUL character");
    let value: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    // Clipboard ownership transfers only after SetClipboardData succeeds.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, value.len() * 2)?;
        let buffer = GlobalLock(memory);
        if buffer.is_null() {
            let _ = GlobalFree(Some(memory));
            anyhow::bail!("Cannot allocate clipboard text");
        }
        std::ptr::copy_nonoverlapping(value.as_ptr(), buffer.cast::<u16>(), value.len());
        let _ = GlobalUnlock(memory);
        let owner = Some(GetActiveWindow());
        let mut opened = OpenClipboard(owner);
        for _ in 0..4 {
            if opened.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
            opened = OpenClipboard(owner);
        }
        if let Err(error) = opened {
            let _ = GlobalFree(Some(memory));
            return Err(error.into());
        }
        const CF_UNICODETEXT: u32 = 13;
        let result = EmptyClipboard()
            .and_then(|()| SetClipboardData(CF_UNICODETEXT, Some(HANDLE(memory.0))).map(|_| ()));
        let _ = CloseClipboard();
        if result.is_err() {
            let _ = GlobalFree(Some(memory));
        }
        result?;
    }
    Ok(())
}
#[cfg(target_os = "macos")]
pub fn copy(text: &str) -> anyhow::Result<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    anyhow::ensure!(!text.contains('\0'), "Path contains a NUL character");
    // pbcopy decodes stdin with the process locale, which GUI launches often lack.
    let mut child = Command::new("/usr/bin/pbcopy")
        .env("LANG", "en_US.UTF-8")
        .stdin(Stdio::piped())
        .spawn()?;
    let Some(mut stdin) = child.stdin.take() else {
        anyhow::bail!("Cannot open the macOS clipboard");
    };
    let written = stdin.write_all(text.as_bytes());
    drop(stdin);
    let status = child.wait()?;
    written?;
    anyhow::ensure!(status.success(), "The macOS clipboard rejected the text");
    Ok(())
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn copy(_: &str) -> anyhow::Result<()> {
    anyhow::bail!("Native clipboard is currently available on Windows and macOS only")
}

#[cfg(windows)]
pub fn read(limit: usize) -> anyhow::Result<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    unsafe {
        let owner = Some(GetActiveWindow());
        let mut opened = OpenClipboard(owner);
        for _ in 0..4 {
            if opened.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
            opened = OpenClipboard(owner);
        }
        opened?;
        let result = (|| -> anyhow::Result<String> {
            let handle = HGLOBAL(GetClipboardData(13)?.0);
            let capacity = GlobalSize(handle);
            anyhow::ensure!(
                capacity >= 2 && capacity <= limit.saturating_add(1).saturating_mul(2),
                "Clipboard text exceeds the terminal paste limit"
            );
            let buffer = GlobalLock(handle);
            anyhow::ensure!(!buffer.is_null(), "Cannot read clipboard text");
            let value = std::slice::from_raw_parts(buffer.cast::<u16>(), capacity / 2);
            let text = value
                .iter()
                .position(|c| *c == 0)
                .map(|end| String::from_utf16_lossy(&value[..end]));
            let _ = GlobalUnlock(handle);
            let text = text.ok_or_else(|| anyhow::anyhow!("Clipboard text is not terminated"))?;
            anyhow::ensure!(
                text.len() <= limit,
                "Clipboard text exceeds the terminal paste limit"
            );
            Ok(text)
        })();
        let _ = CloseClipboard();
        result
    }
}
#[cfg(target_os = "macos")]
pub fn read(limit: usize) -> anyhow::Result<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new("/usr/bin/pbpaste")
        .env("LANG", "en_US.UTF-8")
        .stdout(Stdio::piped())
        .spawn()?;
    let Some(stdout) = child.stdout.take() else {
        anyhow::bail!("Cannot read the macOS clipboard");
    };
    let mut bytes = Vec::new();
    let read = stdout.take(limit as u64 + 1).read_to_end(&mut bytes);
    if bytes.len() > limit {
        let _ = child.kill();
        let _ = child.wait();
        anyhow::bail!("Clipboard text exceeds the terminal paste limit");
    }
    let status = child.wait()?;
    read?;
    anyhow::ensure!(status.success(), "Cannot read the macOS clipboard");
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn read(_: usize) -> anyhow::Result<String> {
    anyhow::bail!("Native clipboard is currently available on Windows and macOS only")
}
