//! The top layer (MS-PST 2.4): the store, its folders, messages and attachments.

pub(crate) mod named;
mod object;

use std::cell::OnceCell;
use std::io;
use std::rc::Rc;

pub(crate) use named::{BUCKET_COUNT, STREAM_ENTRY, STREAM_GUID, STREAM_STRING};
pub use named::{NamedEntry, NamedMap, NamedPropertyGuid, NamedPropertyId, PS_MAPI, PS_PUBLIC_STRINGS};
pub use object::{Attachment, AttachmentData, MAX_EMBEDDED_DEPTH, Message};

use crate::ltp::{Heap, Properties, PropertyValue, Table};
use crate::ndb::*;
use crate::util::{invalid, short, u32_at};

/// The message store's node (MS-PST 2.4.1).
pub(crate) const NID_MESSAGE_STORE: u32 = 0x21;
/// The name-to-ID map's node (MS-PST 2.4.7).
pub(crate) const NID_NAME_TO_ID_MAP: u32 = 0x61;

/// `PidTagIpmSubtreeEntryId`.
const IPM_SUBTREE: u16 = 0x35E0;
/// `PidTagDisplayName`.
const DISPLAY_NAME: u16 = 0x3001;
/// The root folder's node (MS-PST 2.4.1).
pub(crate) const NID_ROOT_FOLDER: u32 = 0x122;

/// The set of properties of a node, read from its data and subnode trees.
pub(crate) fn node_properties(pst: &PstFile, data: u64, sub: u64) -> io::Result<(Properties, SubNodes)> {
    let heap = Heap::read(pst, data)?;
    let subs = pst.subnodes(sub)?;
    let props = crate::ltp::read_properties(pst, &heap, &subs)?;
    Ok((props, subs))
}

/// A data file's message store: where its folders are.
pub struct PstStore {
    pst: Rc<PstFile>,
    props: Properties,
}

impl PstStore {
    /// A store with no properties yet, for a file being made.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn bare(pst: Rc<PstFile>) -> Rc<PstStore> {
        Rc::new(PstStore { pst, props: Properties::default() })
    }

    /// The store of the file `pst`.
    pub fn read(pst: Rc<PstFile>) -> io::Result<Rc<PstStore>> {
        let node = pst.node(NID_MESSAGE_STORE)?;
        let (props, _) = node_properties(&pst, node.data, node.sub)?;
        Ok(Rc::new(PstStore { pst, props }))
    }

    pub fn pst(&self) -> &Rc<PstFile> {
        &self.pst
    }

    pub fn properties(&self) -> &Properties {
        &self.props
    }

    /// The node of the folder that holds the mailbox's folders (the IPM subtree).
    pub fn ipm_subtree(&self) -> io::Result<u32> {
        match self.props.get(IPM_SUBTREE) {
            Some(PropertyValue::Binary(b)) => node_of_entry_id(b.buffer()),
            _ if self.pst.is_offline() => self.offline_subtree(),
            _ => Err(invalid("the store doesn't say where its folders are")),
        }
    }

    /// An offline copy's IPM subtree: its store names folders by the server's IDs, not by node,
    /// and keeps the server mailbox's own folders under the root, by their names there (never
    /// translated): "Root - Mailbox", then "IPM_SUBTREE". Each folder is looked at once, its name
    /// alone, and only so many: Outlook's root holds about a dozen.
    fn offline_subtree(&self) -> io::Result<u32> {
        const LOOKED_AT: usize = 1024;
        let mut at = NID_ROOT_FOLDER;
        for name in ["Root - Mailbox", "IPM_SUBTREE"] {
            let folder = self.open_folder(at)?;
            let rows = folder.read_hierarchy_table()?;
            let mut seen = std::collections::HashSet::new();
            let named = |nid: u32| {
                matches!(nid & NID_TYPE_MASK, NID_TYPE_NORMAL_FOLDER | NID_TYPE_SEARCH_FOLDER)
                    && self.message_properties(nid, &[DISPLAY_NAME]).is_ok_and(|p| p.display_name().is_ok_and(|n| n == name))
            };
            let child =
                rows.iter().flat_map(|t| t.rows_matrix()).map(|r| r.id()).filter(|nid| seen.insert(*nid)).take(LOOKED_AT).find(|&nid| named(nid));
            at = child.ok_or_else(|| invalid("the offline copy doesn't say where its folders are"))?;
        }
        Ok(at)
    }

    /// The folder at node `nid`.
    pub fn open_folder(&self, nid: u32) -> io::Result<Rc<PstFolder>> {
        if !matches!(nid & NID_TYPE_MASK, NID_TYPE_NORMAL_FOLDER | NID_TYPE_SEARCH_FOLDER) {
            return Err(invalid(format!("node {nid:#x} isn't a folder")));
        }
        let node = self.pst.node(nid)?;
        let (props, _) = node_properties(&self.pst, node.data, node.sub)?;
        Ok(Rc::new(PstFolder {
            pst: self.pst.clone(),
            nid,
            props,
            hierarchy: OnceCell::new(),
            contents: OnceCell::new(),
            associated: OnceCell::new(),
        }))
    }

    /// Those of `ids` among the properties of the message at node `nid`, and nothing else of it.
    pub fn message_properties(&self, nid: u32, ids: &[u16]) -> io::Result<Properties> {
        let node = self.pst.node(nid)?;
        let heap = Heap::read(&self.pst, node.data)?;
        let subs = self.pst.subnodes(node.sub)?;
        crate::ltp::read_some(&self.pst, &heap, &subs, &|id| ids.contains(&id))
    }

    /// The file's name-to-ID map.
    pub fn named_property_map(&self) -> io::Result<NamedMap> {
        let node = self.pst.node(NID_NAME_TO_ID_MAP)?;
        let (props, _) = node_properties(&self.pst, node.data, node.sub)?;
        Ok(NamedMap::new(props))
    }
}

/// The node an entry ID names: its last four bytes (MS-PST 2.4.3.2).
pub(crate) fn node_of_entry_id(b: &[u8]) -> io::Result<u32> {
    if b.len() != 24 {
        return Err(invalid("an entry ID of the wrong size"));
    }
    u32_at(b, 20).map_err(|_| short())
}

type Cached = OnceCell<Option<Rc<Table>>>;

/// A folder.
pub struct PstFolder {
    pst: Rc<PstFile>,
    nid: u32,
    props: Properties,
    hierarchy: Cached,
    contents: Cached,
    associated: Cached,
}

impl PstFolder {
    pub fn node(&self) -> u32 {
        self.nid
    }

    pub fn properties(&self) -> &Properties {
        &self.props
    }

    /// The table of the node beside this folder's, of the given type: `None` when there is none
    /// or it can't be read.
    fn table(&self, kind: u32) -> Option<Rc<Table>> {
        let pst = &self.pst;
        let node = pst.node((self.nid & !NID_TYPE_MASK) | kind).ok()?;
        match Table::read(pst.clone(), node.data, node.sub) {
            Ok(t) => Some(Rc::new(t)),
            Err(e) => {
                log::warn!("a folder's table could not be read: {e}");
                None
            }
        }
    }

    /// The folders in this one.
    pub fn hierarchy_table(&self) -> Option<&Rc<Table>> {
        self.hierarchy.get_or_init(|| self.table(NID_TYPE_HIERARCHY_TABLE)).as_ref()
    }

    /// The messages in this one.
    pub fn contents_table(&self) -> Option<&Rc<Table>> {
        self.contents.get_or_init(|| self.table(NID_TYPE_CONTENTS_TABLE)).as_ref()
    }

    /// The table of the node beside this folder's, of the given type, read now: `None` when the
    /// folder has no such node, an error when it has one that can't be read.
    fn read_table(&self, kind: u32) -> io::Result<Option<Rc<Table>>> {
        let node = match self.pst.node((self.nid & !NID_TYPE_MASK) | kind) {
            Ok(node) => node,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        Table::read(self.pst.clone(), node.data, node.sub).map(|t| Some(Rc::new(t)))
    }

    /// The folders in this one, for a caller that must tell a folder with none from one whose
    /// table can't be read ([`PstFolder::hierarchy_table`] gives `None` for both): `None` only
    /// when the folder has no such table.
    pub fn read_hierarchy_table(&self) -> io::Result<Option<Rc<Table>>> {
        self.read_table(NID_TYPE_HIERARCHY_TABLE)
    }

    /// The messages in this one, told apart as [`PstFolder::read_hierarchy_table`] tells them.
    pub fn read_contents_table(&self) -> io::Result<Option<Rc<Table>>> {
        self.read_table(NID_TYPE_CONTENTS_TABLE)
    }

    /// The hidden messages in this one.
    pub fn associated_table(&self) -> Option<&Rc<Table>> {
        self.associated.get_or_init(|| self.table(NID_TYPE_ASSOC_CONTENTS_TABLE)).as_ref()
    }
}
