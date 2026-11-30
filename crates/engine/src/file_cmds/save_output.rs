use crate::session::Session;

/// An archive that was written successfully. Only the same project can adopt its path.
pub struct SaveOutput {
    pub path: String,
    pub(super) project_id: u64,
    pub(super) saved_revision: Option<u64>,
    pub(super) adopt: bool,
    pub(super) references: Option<Vec<texturecraft_core::Reference>>,
    pub(super) folder: Option<std::path::PathBuf>,
}

impl SaveOutput {
    /// Apply the saved path without clearing edits made since the snapshot.
    pub fn apply(&self, session: &mut Session) {
        if session.project_id != self.project_id {
            return;
        }

        if self.adopt {
            // Links added since the snapshot are relative to the folder the session is still in
            let old_base = session.reference_base();
            session.path = Some(self.path.clone());

            // An undo after Save As in another folder keeps pointing at the same files
            if let Some(references) = &self.references {
                session.adopt_reference_paths(references);
                if let Some(folder) = &self.folder {
                    session.rebase_new_references(references, old_base.as_deref(), folder);
                }
            }

            // A stroke started after capture changes the revision only when committed
            if self.saved_revision == Some(session.save_revision) {
                session.modified = false;
            }
        }

        session.log.info("Project", format!("Saved {}", self.path));
    }
}
