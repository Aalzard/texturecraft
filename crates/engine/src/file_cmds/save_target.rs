pub(super) struct SaveTarget {
    pub(super) project_id: u64,
    pub(super) saved_revision: Option<u64>,
    pub(super) adopt: bool,
    pub(super) path: String,
    /// The linked references as written for the save's folder (None when the folder is unknown)
    pub(super) references: Option<Vec<texturecraft_core::Reference>>,
    /// The folder the project file lands in (None when it is unknown)
    pub(super) folder: Option<std::path::PathBuf>,
}
