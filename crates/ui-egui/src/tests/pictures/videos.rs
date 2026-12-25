//! Video attachments' thumbnails: their files written and their frames decoded on the pictures
//! lane, not in a frame, and no more of them kept than so many.

use super::*;

/// Services whose platform gives every video a frame.
struct Frames;

impl crate::Services for Frames {
    stub_services!();
    fn video_frame(&mut self, _: &std::path::Path) -> crate::VideoFrame {
        crate::VideoFrame::Ready(png(32, 18))
    }
}

/// Services whose platform makes each video's frame of what its file holds: as many pixels
/// wide as 8 plus its first byte.
struct OwnFrames;

impl crate::Services for OwnFrames {
    stub_services!();
    fn video_frame(&mut self, path: &std::path::Path) -> crate::VideoFrame {
        match std::fs::read(path).ok().and_then(|d| d.first().copied()) {
            Some(b) => crate::VideoFrame::Ready(png(8 + u32::from(b), 8)),
            None => crate::VideoFrame::Unavailable,
        }
    }
}

/// Services whose platform has no way to make a video's frame.
struct NoFrames;

impl crate::Services for NoFrames {
    stub_services!();
}

/// A video clicked while its message is still coming (its text first, issue #24) waits for it: it
/// was noted as one with no preview, and stayed so once the message was there.
#[test]
fn a_video_still_downloading_is_waited_for() {
    let ctx = egui::Context::default();
    let (mut a, _) = app("video-coming");
    a.services = Box::new(OwnFrames);
    frame(&ctx, &mut a, vec![]);
    let k = with_files(&mut a, 9070, vec![("clip.mp4".into(), "video/mp4", vec![1u8; 64])]);
    a.run("list.open", json!({"key": k.to_id()}));
    frame(&ctx, &mut a, vec![]);
    let coming = |a: &mut MailApp, yes: bool| {
        if let Some(r) = a.session.reading.as_mut() {
            r.text_first = yes;
        }
    };
    coming(&mut a, true);
    a.ui.attachment_view = Some((k.clone(), 0));
    pump(&ctx, &mut a, WINDOW, 5, |_| false);
    assert_eq!((a.ui.video_thumbs.len(), a.ui.video_files.len()), (0, 0), "nothing noted yet");
    assert!(!drawn_text(&ctx, &mut a, WINDOW).iter().any(|d| d.text == "There's no preview for this file."));
    coming(&mut a, false);
    pump(&ctx, &mut a, WINDOW, 10, |_| false);
    assert!(a.ui.video_thumbs.iter().all(|(_, t)| t.is_some()) && a.ui.video_thumbs.len() == 1, "its frame once it came");
}

/// The widths of the video thumbnails shown of `key`, by attachment, once each of its videos has
/// been looked at (its chip clicked).
fn thumb_widths(ctx: &egui::Context, a: &mut MailApp, key: &MessageKey, videos: usize) -> Vec<usize> {
    a.run("list.open", json!({"key": key.to_id()}));
    for i in 0..videos {
        a.ui.attachment_view = Some((key.clone(), i));
        pump(ctx, a, WINDOW, 20, |a| a.ui.video_thumbs.iter().any(|((k, n), t)| k == key && *n == i && t.is_some()));
    }
    let mut widths: Vec<(usize, usize)> =
        a.ui.video_thumbs.iter().filter(|((k, _), _)| k == key).filter_map(|((_, i), t)| Some((*i, t.as_ref()?.size()[0]))).collect();
    widths.sort_unstable();
    widths.into_iter().map(|(_, w)| w).collect()
}

/// A video is another program's to decode: showing its message writes no file for one and asks
/// for no frame, whoever sent it. Its chip clicked, its frame is shown, as a picture is, and is
/// the chip's thumbnail from then on.
#[test]
fn a_video_is_decoded_only_once_it_is_clicked() {
    let ctx = egui::Context::default();
    let (mut a, _) = app("video-clicked");
    a.services = Box::new(OwnFrames);
    frame(&ctx, &mut a, vec![]);
    let k = with_files(&mut a, 9060, vec![("one.mp4".into(), "video/mp4", vec![1u8; 64]), ("two.mp4".into(), "video/mp4", vec![2u8; 64])]);
    a.run("list.open", json!({"key": k.to_id()}));
    pump(&ctx, &mut a, WINDOW, 10, |_| false);
    assert!(drawn_text(&ctx, &mut a, WINDOW).iter().any(|d| d.text == "one.mp4"), "its chip shows");
    assert!(a.ui.video_files.is_empty(), "no file written for the message shown");
    assert!(a.ui.video_frames.is_empty(), "no frame asked for");
    assert_eq!(a.ui.video_thumbs.len(), 0);
    // The second one clicked: it alone.
    a.ui.attachment_view = Some((k.clone(), 1));
    pump(&ctx, &mut a, WINDOW, 10, |_| false);
    let made: Vec<(usize, bool)> = a.ui.video_thumbs.iter().map(|((_, i), t)| (*i, t.is_some())).collect();
    assert_eq!(made, vec![(1, true)]);
    assert_eq!(a.ui.video_files.len(), 1);
    let none = |a: &mut MailApp| drawn_text(&ctx, a, WINDOW).iter().any(|d| d.text == "There's no preview for this file.");
    assert!(!none(&mut a), "its frame shows");
    // Back at the message, the chip keeps it, and nothing more is made.
    a.ui.attachment_view = None;
    pump(&ctx, &mut a, WINDOW, 5, |_| false);
    assert_eq!((a.ui.video_thumbs.len(), a.ui.video_files.len()), (1, 1));
    // One no frame can be made of says there's no preview.
    a.services = Box::new(NoFrames);
    a.ui.attachment_view = Some((k, 0));
    pump(&ctx, &mut a, WINDOW, 10, |_| false);
    assert!(none(&mut a), "said, with Open and Save as");
}

/// Two videos of the same name each have their own file for the platform's decoder, and so
/// their own thumbnail: two in one message (both were written to one file, and both chips
/// showed the frame of whichever was written last), in two messages, and the same message's
/// in two data folders (a portable copy beside the installed one: the scratch folder is the
/// user's, not the data folder's).
#[test]
fn videos_of_one_name_each_have_their_own_thumbnail() {
    let ctx = egui::Context::default();
    let (mut a, _) = app("video-names");
    a.services = Box::new(OwnFrames);
    frame(&ctx, &mut a, vec![]);
    let both = with_files(&mut a, 9040, vec![("clip.mp4".into(), "video/mp4", vec![1u8; 64]), ("clip.mp4".into(), "video/mp4", vec![5u8; 64])]);
    assert_eq!(thumb_widths(&ctx, &mut a, &both, 2), vec![9, 13], "each its own frame");
    let files: Vec<&std::path::PathBuf> = a.ui.video_files.iter().filter(|((k, _), _)| *k == both).map(|(_, p)| p).collect();
    assert_eq!(files.len(), 2);
    assert_ne!(files[0], files[1], "each its own file");
    // Two messages, each with its clip.
    let first = with_files(&mut a, 9041, vec![("clip.mp4".into(), "video/mp4", vec![2u8; 64])]);
    let second = with_files(&mut a, 9042, vec![("clip.mp4".into(), "video/mp4", vec![3u8; 64])]);
    assert_eq!(thumb_widths(&ctx, &mut a, &first, 1), vec![10]);
    assert_eq!(thumb_widths(&ctx, &mut a, &second, 1), vec![11]);
    // The same message (account, folder, uid) in another data folder, with another clip.
    let (mut b, _) = app("video-names-other");
    b.services = Box::new(OwnFrames);
    frame(&ctx, &mut b, vec![]);
    let there = with_files(&mut b, 9041, vec![("clip.mp4".into(), "video/mp4", vec![4u8; 64])]);
    assert_eq!(there, first, "one key in both");
    let ctx_b = egui::Context::default();
    assert_eq!(thumb_widths(&ctx_b, &mut b, &there, 1), vec![12]);
    let file = |x: &MailApp| x.ui.video_files.iter().find(|((k, _), _)| *k == first).map(|(_, p)| p.clone());
    assert!(file(&a).is_some());
    assert_ne!(file(&b), file(&a), "each data folder's own file");
}

/// A message opened from a file is in no cache: its files are previewed from the file's own
/// bytes, a text and a video alike (both said there was no preview).
#[test]
fn a_message_files_attachments_are_previewed() {
    let ctx = egui::Context::default();
    let (mut a, _) = app("video-message-file");
    a.services = Box::new(OwnFrames);
    frame(&ctx, &mut a, vec![]);
    let raw = b"From: Pat <pat@studio.example>\r\nSubject: Clip\r\nMIME-Version: 1.0\r\n\
        Content-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n--b1\r\nContent-Type: text/plain\r\n\r\nHere.\r\n\
        --b1\r\nContent-Type: video/mp4\r\nContent-Disposition: attachment; filename=\"clip.mp4\"\r\n\r\nABCD\r\n\
        --b1\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename=\"notes.txt\"\r\n\r\nThe first line.\r\n--b1--\r\n";
    let file = a.session.store.as_ref().unwrap().root().join("clip.eml");
    std::fs::write(&file, raw).unwrap();
    a.session.run("file.open", &json!({"path": file.to_string_lossy()})).unwrap();
    let w = a.session.windows.last().unwrap();
    let key = w.key.clone();
    pump(&ctx, &mut a, WINDOW, 5, |_| false);
    let raw_index = |name: &str| mailcraft_engine::mime::parse(raw).unwrap().attachments.iter().find(|x| x.name == name).unwrap().index;
    a.ui.attachment_view = Some((key.clone(), raw_index("notes.txt")));
    pump(&ctx, &mut a, WINDOW, 5, |_| false);
    assert!(drawn_text(&ctx, &mut a, WINDOW).iter().any(|d| d.text.contains("The first line.")), "the text file");
    a.ui.attachment_view = Some((key.clone(), raw_index("clip.mp4")));
    pump(&ctx, &mut a, WINDOW, 10, |_| false);
    let widths: Vec<usize> = a.ui.video_thumbs.iter().filter_map(|(_, t)| Some(t.as_ref()?.size()[0])).collect();
    assert_eq!(widths, vec![8 + usize::from(b'A')], "a frame of the video in the file");
}

/// More videos clicked in a message than video thumbnails are kept: each has its frame while the
/// message is shown, and no frame makes a texture once they do (one past them was decoded again
/// every frame).
#[test]
fn videos_past_those_kept_make_no_texture_each_frame() {
    let (mut a, _) = app("many-videos");
    let ctx = egui::Context::default();
    a.services = Box::new(Frames);
    frame(&ctx, &mut a, vec![]);
    let files = (0..70).map(|i| (format!("clip {i}.mp4"), "video/mp4", vec![i as u8; 64])).collect();
    let k = with_files(&mut a, 9018, files);
    a.run("list.open", json!({"key": k.to_id()}));
    for i in 0..70 {
        a.ui.attachment_view = Some((k.clone(), i));
        pump(&ctx, &mut a, WINDOW, 5, |_| false);
    }
    let input = || RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, WINDOW)), ..Default::default() };
    for _ in 0..10 {
        ctx.run_ui(input(), |ui| a.ui(ui)).textures_delta.clear();
    }
    assert_eq!(a.ui.video_thumbs.iter().filter(|(_, t)| t.is_some()).count(), 70, "each has its frame");
    for _ in 0..5 {
        let out = ctx.run_ui(input(), |ui| a.ui(ui));
        assert!(out.textures_delta.set.is_empty(), "{} textures made", out.textures_delta.set.len());
    }
}

/// Services that keep the pictures lane's work for the test to run when it says (the reading
/// lane's is done at once), and whose platform gives every video a frame.
struct HeldFrames(std::sync::Arc<std::sync::Mutex<Vec<crate::Work>>>);

impl crate::Services for HeldFrames {
    stub_services!();
    fn video_frame(&mut self, _: &std::path::Path) -> crate::VideoFrame {
        crate::VideoFrame::Ready(png(32, 18))
    }
    fn background(&mut self, lane: crate::Lane, work: crate::Work) -> Result<(), crate::Work> {
        if lane != crate::Lane::Pictures {
            return Err(work);
        }
        self.0.lock().unwrap().push(work);
        Ok(())
    }
    fn has_background(&self) -> bool {
        true
    }
}

/// A video clicked has its file written out and the platform's frame decoded on the pictures
/// lane: the frames that show it read and write nothing for it (on a real file,
/// reading a message to write its 1.7 MB video held its first frame for 12 ms), and the
/// thumbnail shows once that work is done. Work for a message left does nothing.
#[test]
fn a_video_is_written_and_decoded_off_the_window() {
    let (mut a, _) = app("video-held");
    let ctx = egui::Context::default();
    let held = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    a.services = Box::new(HeldFrames(held.clone()));
    frame(&ctx, &mut a, vec![]);
    let left = with_files(&mut a, 9031, vec![("left.mp4".into(), "video/mp4", vec![3u8; 64])]);
    let k = with_files(&mut a, 9030, vec![("clip.mp4".into(), "video/mp4", vec![7u8; 64])]);
    let take = || std::mem::take(&mut *held.lock().unwrap());
    // Opened and left before its work ran: cancelled, it writes nothing.
    a.run("list.open", json!({"key": left.to_id()}));
    a.ui.attachment_view = Some((left.clone(), 0));
    pump(&ctx, &mut a, WINDOW, 2, |_| false);
    a.run("list.open", json!({"key": k.to_id()}));
    a.ui.attachment_view = Some((k.clone(), 0));
    pump(&ctx, &mut a, WINDOW, 3, |_| false);
    assert!(a.ui.video_files.is_empty(), "no file written in a frame");
    let work = take();
    assert_eq!(work.len(), 2, "the file of each, asked once");
    assert!(work[0].cancelled.load(std::sync::atomic::Ordering::Relaxed), "the one left is cancelled");
    for w in work {
        (w.run)();
    }
    pump(&ctx, &mut a, WINDOW, 2, |_| false);
    assert_eq!(a.ui.video_files.len(), 1, "the file of the one shown, and only it");
    assert!(a.ui.video_files.keys().all(|(m, _)| *m == k));
    // The platform's frame came: decoded on the lane too, not in a frame.
    pump(&ctx, &mut a, WINDOW, 2, |_| false);
    assert!(a.ui.video_thumbs.is_empty(), "nothing decoded in a frame");
    let work = take();
    assert_eq!(work.len(), 1, "the frame's decoding, asked once");
    for w in work {
        (w.run)();
    }
    pump(&ctx, &mut a, WINDOW, 2, |_| false);
    assert!(a.ui.video_thumbs.iter().all(|(_, t)| t.is_some()) && a.ui.video_thumbs.len() == 1, "its thumbnail shows");
    assert!(take().is_empty(), "nothing asked again");
}

/// Found in audit (#228): the platform's frame of every video looked at was kept for the
/// session. A frame made into its thumbnail goes; of those its message left before they came,
/// a few are kept, those asked for least recently going first, never one asked for in this
/// frame.
#[test]
fn video_frames_are_not_kept_for_the_session() {
    let ctx = egui::Context::default();
    let (mut a, _) = app("video-frames-kept");
    a.services = Box::new(OwnFrames);
    frame(&ctx, &mut a, vec![]);
    let k = with_files(&mut a, 9050, vec![("one.mp4".into(), "video/mp4", vec![1u8; 64]), ("two.mp4".into(), "video/mp4", vec![2u8; 64])]);
    assert_eq!(thumb_widths(&ctx, &mut a, &k, 2), vec![9, 10]);
    pump(&ctx, &mut a, WINDOW, 3, |_| false);
    assert!(a.ui.video_frames.values().all(|(f, _)| !matches!(f, crate::VideoFrame::Ready(_))), "made into thumbnails: not kept");
    assert_eq!(thumb_widths(&ctx, &mut a, &k, 2), vec![9, 10], "the thumbnails stay");
    // Frames that came for messages left: no more than so many.
    let now = a.ui.pictures.frame();
    for i in 0..40u64 {
        a.ui.video_frames.insert(std::path::PathBuf::from(format!("left-{i}.mp4")), (crate::VideoFrame::Ready(png(8, 8)), i % now.max(1)));
    }
    a.ui.video_frames.insert("shown.mp4".into(), (crate::VideoFrame::Ready(png(8, 8)), now));
    a.ui.video_frames.insert("none.mp4".into(), (crate::VideoFrame::Unavailable, 0));
    crate::reading::bound_video_frames(&mut a.ui);
    let ready: Vec<&std::path::PathBuf> =
        a.ui.video_frames.iter().filter(|(_, (f, _))| matches!(f, crate::VideoFrame::Ready(_))).map(|(p, _)| p).collect();
    assert_eq!(ready.len(), 16, "{ready:?}");
    assert!(a.ui.video_frames.contains_key(std::path::Path::new("shown.mp4")), "asked for in this frame: kept");
    assert!(a.ui.video_frames.contains_key(std::path::Path::new("none.mp4")), "one that can't be made stays noted");
}
