//! Pictures in mail written and quoted: inline ones with their names and sizes, a signature's,
//! one copied from Word or kept on this computer, and every one of a message replied to.

use super::*;

#[test]
fn formatted_mail_with_inline_pictures() {
    let d = Draft {
        to: vec![EmailAddress::new("", "ann@studio.example")],
        subject: "Look".into(),
        body: "See the picture.".into(),
        html: Some("<p>See the <b>picture</b>.</p><img src=\"cid:pic1@mailcraft\" alt=\"pic\">".into()),
        inline: vec![InlinePicture { cid: "pic1@mailcraft".into(), name: "p.png".into(), mime: "image/png".into(), data: vec![9, 9] }],
        ..Default::default()
    };
    let raw = build(&d, &EmailAddress::new("", "z@studio.example"), 0, "f@x").unwrap();
    let text = String::from_utf8_lossy(&raw).to_ascii_lowercase();
    assert!(text.contains("multipart/alternative") && text.contains("multipart/related"), "{text}");
    let p = parse(&raw).unwrap();
    assert_eq!(p.text.trim(), "See the picture.");
    assert!(p.rich.iter().flatten().any(|s| s.bold && s.text == "picture"));
    assert_eq!(p.images, vec!["cid:pic1@mailcraft".to_string()]);
    let pic = p.attachments.iter().find(|a| a.content_id.as_deref() == Some("pic1@mailcraft")).unwrap();
    assert!(pic.inline);
    assert_eq!(attachment_data(&raw, pic.index).unwrap(), vec![9, 9]);
}

/// A picture the HTML shows goes out under its name (`filename=` and `name=`, as Outlook writes
/// them; one pasted in, `local3`, with its type's extension, and one in another script encoded),
/// so another client and a saved copy have it, and it stays inline with no paperclip; shown by
/// nothing, the same picture is a file. One without a name is written as before.
#[test]
fn a_named_inline_picture_keeps_its_name_and_no_paperclip() {
    let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
    let pic = |cid: &str, name: &str| InlinePicture { cid: cid.into(), name: name.into(), mime: "image/png".into(), data: png.clone() };
    let d = Draft {
        to: vec![EmailAddress::new("", "ann@studio.example")],
        subject: "Logo".into(),
        body: "Hi".into(),
        html: Some("<p>Hi</p><img src=\"cid:a@x\"><img src=\"cid:b@x\"><img src=\"cid:c@x\">".into()),
        inline: vec![pic("a@x", "logo.png"), pic("b@x", "local3"), pic("c@x", "café.png")],
        ..Default::default()
    };
    let raw = build(&d, &EmailAddress::new("", "z@studio.example"), 0, "n@x").unwrap();
    let text = String::from_utf8_lossy(&raw);
    assert!(text.contains("filename=\"logo.png\"") && text.contains("name=\"logo.png\""), "{text}");
    let p = parse(&raw).unwrap();
    let parts: Vec<_> = p.attachments.iter().map(|a| (a.name.as_str(), a.inline, a.content_id.as_deref().unwrap_or_default())).collect();
    assert_eq!(parts, [("logo.png", true, "a@x"), ("local3.png", true, "b@x"), ("café.png", true, "c@x")]);
    assert!(!draft_carries_files(&d));
    assert!(!summary_from_full(&raw, key(), Flags::default(), 0, 0).has_attachments);
    let doc = index_doc(&raw);
    assert_eq!((doc.files, doc.names.len()), (0, 0), "{:?}", doc.names);

    let unshown = Draft { html: Some("<p>Hi</p>".into()), ..d.clone() };
    let raw = build(&unshown, &EmailAddress::new("", "z@studio.example"), 0, "n@x").unwrap();
    assert!(draft_carries_files(&unshown));
    assert!(summary_from_full(&raw, key(), Flags::default(), 0, 0).has_attachments);

    let unnamed = Draft { inline: vec![pic("a@x", " ")], ..d };
    let raw = build(&unnamed, &EmailAddress::new("", "z@studio.example"), 0, "n@x").unwrap();
    let text = String::from_utf8_lossy(&raw);
    assert!(text.contains("Content-Disposition: inline\r\n") && !text.contains("filename"), "{text}");
}

/// Issue #10: pictures carry the size their `<img>` sets (attributes, or the style's, which wins),
/// each one its own when several share an address; none when nothing is set.
#[test]
fn pictures_carry_the_size_the_message_sets() {
    use layout::Width;
    let html = r#"<p><img src="cid:logo" width="200" height="50" alt="Studio">
        <img src="cid:hero" width="600" style="display:block; width:100%; max-width:600px; height:auto" alt="Hero">
        <img src="cid:dot" width="20" height="20" alt="">x
        <img src="cid:tall" height="100px" alt="H">
        <img src="cid:dot" width="40" alt="">y
        <img src="cid:plain" alt="P">
        <img src="cid:odd" width="-5" height="1e9" alt="O"></p>"#;
    let rich = html_to_rich(html);
    let sizes: Vec<(String, Option<ImageSize>)> = rich.iter().flatten().filter_map(|sp| Some((sp.image.clone()?, sp.image_size))).collect();
    let of = |src: &str, n: usize| sizes.iter().filter(|(s, _)| s == src).nth(n).and_then(|(_, z)| *z);
    assert_eq!(of("cid:logo", 0), Some(ImageSize { width: Some(Width::Px(200)), height: Some(50), max_width: None }));
    assert_eq!(of("cid:hero", 0), Some(ImageSize { width: Some(Width::Percent(100)), height: None, max_width: Some(600) }), "the style wins");
    assert_eq!(of("cid:dot", 0), Some(ImageSize { width: Some(Width::Px(20)), height: Some(20), max_width: None }));
    assert_eq!(of("cid:dot", 1), Some(ImageSize { width: Some(Width::Px(40)), height: None, max_width: None }), "each its own");
    assert_eq!(of("cid:tall", 0), Some(ImageSize { width: None, height: Some(100), max_width: None }));
    assert_eq!(of("cid:plain", 0), None);
    let odd = of("cid:odd", 0).unwrap_or_default();
    assert!(odd.width.is_none() && odd.height == Some(4000), "nonsense is left out or held to 4000: {odd:?}");
}

/// Issue #11 (#16's test): a signature keeps its pictures with it, written into the HTML kept
/// with the account, and they come back as pictures in its text, at their widths and with its
/// look; what isn't a picture, is too big or is on the web is left out, and a signature without
/// pictures reads as pasting it does.
#[test]
fn a_signature_keeps_its_pictures() {
    let png = vec![0x89, b'P', b'N', b'G', 1, 2, 3, 4, 5];
    let text = "Riley Park\n\u{FFFC} Studio Lantern";
    let mut st = rich::Styles::plain(text);
    st.restyle(text, 0..10, |s| rich::Style { bold: true, ..s.clone() });
    st.restyle(text, 11..12, |s| rich::Style { picture: Some("logo@x".into()), picture_width: Some(120), ..s.clone() });
    let pic = InlinePicture { cid: "logo@x".into(), name: "logo.png".into(), mime: "image/png".into(), data: png.clone() };
    let html = embed_pictures(&rich::to_html(text, &st), &[pic]);
    assert!(html.contains("src=\"data:image/png;base64,iVBORwECAwQF\"") && !html.contains("cid:"), "{html}");
    let (t, s, pictures) = signature_html(&html);
    assert_eq!(t, text);
    assert!(s.style(0).bold, "the name stays bold");
    let p = s.style(11);
    assert_eq!((p.picture.as_deref(), p.picture_width), (Some("signature1@mailcraft"), Some(120)));
    assert_eq!(pictures.len(), 1);
    assert_eq!((pictures[0].cid.as_str(), pictures[0].mime.as_str(), &pictures[0].data), ("signature1@mailcraft", "image/png", &png));
    // A signature that starts with its picture: the picture is its first character still.
    let (mut text, mut styles) = rich::from_markup("**Riley Moreno**\nStudio Lantern");
    rich::splice(&mut text, &mut styles, 0..0, "\u{FFFC}\n", &rich::Styles::plain("\u{FFFC}\n"));
    styles.restyle(&text, 0..1, |s| rich::Style { picture: Some("logo@x".into()), ..s.clone() });
    let pic = InlinePicture { cid: "logo@x".into(), name: "logo.png".into(), mime: "image/png".into(), data: png.clone() };
    let html = embed_pictures(&rich::to_html(&text, &styles), &[pic]);
    assert!(html.contains("<img src=\"data:image/png;base64,iVBORwECAwQF\"") && !html.contains("cid:"), "{html}");
    let (back, back_styles, back_pictures) = signature_html(&html);
    assert_eq!(back, text);
    assert_eq!(back_pictures.len(), 1);
    assert_eq!((back_pictures[0].mime.as_str(), &back_pictures[0].data), ("image/png", &png));
    assert_eq!(back_styles.style(0).picture.as_deref(), Some(back_pictures[0].cid.as_str()));
    assert!(back_styles.style(2).bold && !back_styles.style(0).bold, "the name stays bold");
    // Not pictures, too big, or on the web: left out; the text stays.
    let big = "A".repeat(SIGNATURE_PICTURE_MAX / 3 * 4 + 400);
    let odd = format!(
        "<p>Hi<img src=\"data:image/svg+xml;base64,PHN2Zz4=\"><img src=\"data:image/png;base64,{big}\"><img src=\"https://x.example/a.png\"><img src=\"data:image/png;base64,!!!\">\u{E002}\u{E005}</p>"
    );
    let (t, _, pictures) = signature_html(&odd);
    assert_eq!((t.as_str(), pictures.len()), ("Hi", 0));
    // As before, without pictures: the same text and look as pasting it.
    let plain = "<p><b>Riley</b> · <a href=\"https://studio.example/\">studio</a></p>";
    let (t, s, p) = signature_html(plain);
    assert_eq!((t, s, p.len()), (pasted_html(plain).0, pasted_html(plain).1, 0));
}

/// Issue #11: a signature copied from Word or Outlook with its logo: Word writes the picture into
/// the copied HTML (`data:`) after its own drawing of it (VML, in a comment that only Office reads,
/// pointing at a file of its own); the picture comes along, at the size it was given there.
#[test]
fn a_logo_copied_from_word_comes_along() {
    let png = mailcraft_model::base64::encode(&[0x89, b'P', b'N', b'G', 9, 9]);
    let html = format!(
        "<html><body><!--StartFragment--><p class=MsoNormal><span style='mso-no-proof:yes'><!--[if gte vml 1]><v:shape \
         style='width:135pt;height:40.5pt'><v:imagedata src=\"file:///C:/Users/x/AppData/Local/Temp/msohtmlclip1/01/clip_image001.png\" \
         o:title=\"\"/></v:shape><![endif]--><![if !vml]><img width=180 height=54\r\nsrc=\"data:image/png;base64,{png}\"\r\n\
         v:shapes=\"Picture_x0020_1\"><![endif]></span><o:p></o:p></p>\r\n<p class=MsoNormal><b>Riley Moreno<o:p></o:p></b></p>\r\n\
         <p class=MsoNormal>Studio Lantern<o:p></o:p></p><!--EndFragment--></body></html>"
    );
    let (text, styles, pictures) = signature_html(&html);
    assert_eq!(text, "\u{FFFC}\nRiley Moreno\nStudio Lantern");
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].data, vec![0x89, b'P', b'N', b'G', 9, 9]);
    assert_eq!((styles.style(0).picture.as_deref(), styles.style(0).picture_width), (Some(pictures[0].cid.as_str()), Some(180)));
    assert!(styles.style(2).bold && !styles.style(15).bold);
}

/// Issue #11: pictures older Word and Outlook copy as files of their own are written into the
/// HTML as the reader gives them, however their address is quoted; other addresses, kinds a mail
/// program doesn't show, and those past [`LOCAL_PICTURES`] are left as they are.
#[test]
fn local_pictures_are_written_into_copied_html() {
    let read = |src: &str| match src {
        "file:///a.png" | "file:///b.png" | "file:///c.png" => Some(("image/png".to_string(), vec![1, 2, 3])),
        "file:///d.svg" => Some(("image/svg+xml".to_string(), b"<svg/>".to_vec())),
        _ => None,
    };
    let html = "<img src=\"file:///a.png\" width=9><img\r\nsrc='file:///b.png'><img src=file:///c.png><img src=\"file:///d.svg\"><img src=\"file:///gone.png\"><img src=\"https://x.example/e.png\">";
    let out = local_pictures(html, read);
    assert_eq!(out.matches("src=\"data:image/png;base64,AQID\"").count(), 3, "{out}");
    assert!(out.contains("file:///d.svg") && out.contains("file:///gone.png") && out.contains("https://x.example/e.png"), "{out}");
    let many = "<img src=\"file:///a.png\">".repeat(LOCAL_PICTURES + 2);
    assert_eq!(local_pictures(&many, read).matches("data:").count(), LOCAL_PICTURES);
    assert_eq!(local_pictures("<p>no pictures</p>", read), "<p>no pictures</p>");
    assert_eq!(local_pictures("<img src=\"file:", read), "<img src=\"file:");
}

/// Issue #10 (Larsene): a reply or forward quotes every picture of the message, not "[picture]":
/// one by `cid:`, one by its `Content-Location`, one written into the HTML (`data:`), each sent
/// with it; one on the web by its address (never loaded); a tracking picture left out.
#[test]
fn a_reply_quotes_every_picture() {
    let png = PNG_1X1;
    let raw = format!(
        "From: Zoe <zoe@studio.example>\r\nTo: riley@studio.example\r\nSubject: Frames\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=\"R\"\r\n\r\n\
--R\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<p>Frames:</p><img src=\"cid:a@x\"><img src=\"frame2.png\"><img src=\"data:image/png;base64,{png}\"><img src=\"https://cdn.example/poster.jpg\" width=\"300\"><img src=\"https://open.example/t.gif\" width=\"1\" height=\"1\">\r\n\
--R\r\nContent-Type: image/png\r\nContent-ID: <a@x>\r\nContent-Transfer-Encoding: base64\r\n\r\n{png}\r\n\
--R\r\nContent-Type: image/png\r\nContent-Location: frame2.png\r\nContent-Transfer-Encoding: base64\r\n\r\n{png}\r\n--R--\r\n"
    );
    let mut p = parse(raw.as_bytes()).unwrap();
    let (pictures, used, _) = quoted_pictures_given(&mut p, raw.as_bytes());
    assert_eq!(used, [0, 1]);
    assert_eq!(pictures.len(), 3, "{pictures:?}");
    assert_eq!(pictures[0].cid, "a@x");
    assert!(pictures.iter().all(|q| q.mime == "image/png" && q.data.starts_with(b"\x89PNG")), "{pictures:?}");
    let (d, styles) = reply_doc(&p, ReplyMode::Forward, &[], &Clock::default(), &QuoteWords::default(), "");
    let html = rich::to_html(&d.body, &styles);
    for q in &pictures {
        assert!(html.contains(&format!("<img src=\"cid:{}\"", q.cid)), "{} in {html}", q.cid);
    }
    assert!(html.contains("<img src=\"https://cdn.example/poster.jpg\" width=\"300\""), "{html}");
    assert!(!html.contains("open.example") && !html.contains("[picture]"), "{html}");
    assert_eq!(rich::pictures(&d.body, &styles).len(), 4);
    // Twice the same picture: one copy.
    let twice = raw.replace("<img src=\"frame2.png\">", "<img src=\"cid:a@x\">");
    let mut p = parse(twice.as_bytes()).unwrap();
    assert_eq!(quoted_pictures_given(&mut p, twice.as_bytes()).0.len(), 2);
}
