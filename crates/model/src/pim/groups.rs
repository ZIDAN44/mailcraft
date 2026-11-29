//! Distribution groups (issues #320, #321): who's in one, as the organisation's server lists
//! them, and a group found where someone's calendar was opened.

use serde::{Deserialize, Serialize};

/// Someone in a group, as the server lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupMember {
    pub name: String,
    pub email: String,
    /// A group itself (one inside the group).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group: bool,
    /// Someone with a mailbox on the server (not a contact elsewhere, nor a public folder): one
    /// whose calendar can be opened.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub person: bool,
}

/// An address opened as someone's calendar that's a group's (issue #320), with everyone in it
/// (the groups inside it counted in), to open their calendars instead.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundGroup {
    pub address: String,
    /// Its name, as the directory gives it (empty when it gives none).
    pub name: String,
    pub members: Vec<GroupMember>,
}
