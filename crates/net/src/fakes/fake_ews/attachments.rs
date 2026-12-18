//! Files attached to contacts: `CreateAttachment` and `GetAttachment`, as Exchange keeps a
//! contact's picture (a file flagged `IsContactPhoto`, which its `HasPicture` says is there).

use super::*;

/// A file attached to an item.
#[derive(Clone, Debug)]
pub struct Attached {
    pub id: String,
    pub name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
    /// It's the contact's picture.
    pub photo: bool,
}

impl Data {
    /// A contact's picture, as a contact somebody gave one to has it: the file attached, and the
    /// contact saying so.
    pub fn contact_picture(&mut self, item: &str, bytes: &[u8]) -> String {
        let id = self.id("AT");
        self.attach(
            item,
            Attached { id: id.clone(), name: "ContactPicture.jpg".into(), content_type: "image/jpeg".into(), bytes: bytes.to_vec(), photo: true },
        );
        id
    }

    /// `file` attached to its item, which then lists it (and says it has a picture).
    fn attach(&mut self, item: &str, file: Attached) {
        let listed = parse(&format!(
            "<t:FileAttachment><t:AttachmentId Id=\"{}\"/><t:Name>{}</t:Name><t:ContentType>{}</t:ContentType><t:Size>{}</t:Size>\
             <t:IsInline>false</t:IsInline><t:IsContactPhoto>{}</t:IsContactPhoto></t:FileAttachment>",
            file.id,
            esc(&file.name),
            esc(&file.content_type),
            file.bytes.len(),
            file.photo
        ));
        if let Some(PimItem { el, .. }) = self.pim.iter_mut().find(|p| p.id == item) {
            if file.photo {
                el.kids.retain(|k| k.name != "HasPicture");
                el.kids.push(El { name: "HasPicture".into(), text: "true".into(), ..Default::default() });
            }
            match el.kids.iter_mut().find(|k| k.name == "Attachments") {
                Some(list) => list.kids.extend(listed.kids),
                None => el.kids.push(El { name: "Attachments".into(), kids: listed.kids, ..Default::default() }),
            }
        }
        self.attachments.push(file);
    }

    pub(super) fn create_attachment(&mut self, op: &El) -> Vec<String> {
        if self.refuse_create_attachment {
            return vec![err("ErrorAccessDenied")];
        }
        let Some(item) = op.child("ParentItemId").and_then(|p| p.attr("Id")).map(str::to_string) else { return vec![err("ErrorInvalidIdMalformed")] };
        if !self.pim.iter().any(|p| p.id == item) {
            return vec![err("ErrorItemNotFound")];
        }
        let mut out = Vec::new();
        for f in op.child("Attachments").map(|a| a.kids.clone()).unwrap_or_default() {
            let id = self.id("AT");
            let file = Attached {
                id: id.clone(),
                name: f.text_of("Name").unwrap_or_default().trim().to_string(),
                content_type: f.text_of("ContentType").unwrap_or("application/octet-stream").trim().to_string(),
                bytes: f.text_of("Content").and_then(|c| unb64(c.trim())).unwrap_or_default(),
                photo: f.text_of("IsContactPhoto").is_some_and(|v| v.trim() == "true"),
            };
            self.attach(&item, file);
            out.push(ok(format!(
                "<m:Attachments><t:FileAttachment><t:AttachmentId Id=\"{id}\" RootItemId=\"{item}\" RootItemChangeKey=\"ck-attached\"/></t:FileAttachment></m:Attachments>"
            )));
        }
        out
    }

    pub(super) fn get_attachment(&self, op: &El) -> Vec<String> {
        if self.refuse_get_attachment {
            return vec![err("ErrorAccessDenied")];
        }
        ids(op.child("AttachmentIds"))
            .into_iter()
            .map(|id| match self.attachments.iter().find(|a| a.id == id) {
                Some(a) => ok(format!(
                    "<m:Attachments><t:FileAttachment><t:AttachmentId Id=\"{}\"/><t:Name>{}</t:Name><t:ContentType>{}</t:ContentType>\
                     <t:Content>{}</t:Content></t:FileAttachment></m:Attachments>",
                    a.id,
                    esc(&a.name),
                    esc(&a.content_type),
                    mailcraft_model::base64::encode(&a.bytes)
                )),
                None => err("ErrorItemNotFound"),
            })
            .collect()
    }
}
