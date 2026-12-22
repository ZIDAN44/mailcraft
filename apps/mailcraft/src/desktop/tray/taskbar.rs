//! How many messages came since MailCraft's windows were last used, over the corner of its button
//! on the Windows taskbar (issue #542), as the Dock's icon says what's unread on a Mac. Gone once
//! a window of MailCraft's is used.
//!
//! The count is Windows' own overlay (`ITaskbarList3::SetOverlayIcon`), set through winsafe. The
//! window's icon with the count drawn in it wouldn't do: a program installed with its shortcut
//! pinned shows the shortcut's icon there.

use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
use mailcraft_ui_egui::MailApp;
use winsafe::prelude::*;
use winsafe::{HICON, HINSTANCE, HWND, ITaskbarList3, IUnknown, IdOicStr, SIZE, co, guard::DestroyIconGuard};

/// The overlay's side: Windows draws it at 16 points, up to twice that in pixels.
const SIDE: u32 = 32;

/// The count over MailCraft's taskbar button.
#[derive(Default)]
pub(crate) struct Taskbar {
    /// What's shown now.
    shown: u32,
    /// The window, once it's found, and the taskbar to tell.
    to: Option<(HWND, ITaskbarList3)>,
    /// It couldn't be, once: said in the log once.
    failed: bool,
}

impl Taskbar {
    /// Once a pass, the window drawn or not: the count as it is now.
    pub(crate) fn follow(&mut self, app: &mut MailApp, ctx: &egui::Context, window: &impl HasWindowHandle) {
        let (new, said) = app.new_on_taskbar(ctx);
        if new == self.shown {
            return;
        }
        // One that can't be shown (the window has no button while it's put away) isn't tried
        // again at every frame: the next count is.
        self.shown = new;
        if let Err(e) = self.show(window, new, &said)
            && !std::mem::replace(&mut self.failed, true)
        {
            log::info!("taskbar: new mail isn't counted on MailCraft's button ({e})");
        }
    }

    fn show(&mut self, window: &impl HasWindowHandle, new: u32, said: &str) -> Result<(), String> {
        if self.to.is_none() {
            let raw = match window.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
                _ => return Err("no window".into()),
            };
            let hwnd = crate::desktop::window_frame::find_window(raw).ok_or("the window wasn't found")?;
            // The window's thread has COM already (winit's drag and drop).
            let list = winsafe::CoCreateInstance::<ITaskbarList3>(&co::CLSID::TaskbarList, None::<&IUnknown>, co::CLSCTX::INPROC_SERVER)
                .map_err(|e| e.to_string())?;
            list.HrInit().map_err(|e| e.to_string())?;
            self.to = Some((hwnd, list));
        }
        let Some((hwnd, list)) = &self.to else { return Ok(()) };
        // Windows keeps a copy: this one goes with the call.
        let icon = if new == 0 { None } else { Some(load(&super::badge::alone(SIDE, new))?) };
        let icon: Option<&HICON> = icon.as_deref();
        list.SetOverlayIcon(hwnd, icon, said).map_err(|e| e.to_string())
    }
}

/// An icon of a picture (RGBA, [`SIDE`] square). Windows makes one without `unsafe` code from a
/// file alone: written where MailCraft's passing files are, read, and taken away.
fn load(rgba: &[u8]) -> Result<DestroyIconGuard, String> {
    let dir = mailcraft_engine::store::scratch_dir("taskbar").ok_or("no temporary folder")?;
    let path = dir.join("new-mail.ico");
    std::fs::write(&path, ico(rgba)?).map_err(|e| e.to_string())?;
    let side = i32::try_from(SIDE).unwrap_or(32);
    let name = path.to_str().ok_or("the temporary folder's name isn't text")?;
    let icon = HINSTANCE::NULL.LoadImageIcon(IdOicStr::from_str(name), SIZE { cx: side, cy: side }, co::LR::LOADFROMFILE);
    let _ = std::fs::remove_file(&path);
    icon.map_err(|e| e.to_string())
}

/// The `.ico` file of a picture (RGBA, [`SIDE`] square): one image, as a PNG.
fn ico(rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    let to = image::codecs::png::PngEncoder::new(&mut png);
    image::ImageEncoder::write_image(to, rgba, SIDE, SIDE, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?;
    let side = u8::try_from(SIDE).unwrap_or(0);
    let len = u32::try_from(png.len()).map_err(|e| e.to_string())?;
    // The file: an icon, one image; the image: its sides, no palette, one plane of 32 bits, its
    // length and where it starts.
    let mut out = vec![0, 0, 1, 0, 1, 0, side, side, 0, 0, 1, 0, 32, 0];
    out.extend(len.to_le_bytes());
    out.extend(22u32.to_le_bytes());
    out.append(&mut png);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows reads the picture made for a count as an icon, and its file doesn't stay.
    #[test]
    fn windows_takes_the_picture_for_a_count() {
        for n in [1, 42, 120] {
            let icon = load(&super::super::badge::alone(SIDE, n)).unwrap();
            assert!(icon.GetIconInfo().is_ok(), "{n}");
        }
        assert!(!mailcraft_engine::store::scratch_dir("taskbar").unwrap().join("new-mail.ico").exists());
    }
}
