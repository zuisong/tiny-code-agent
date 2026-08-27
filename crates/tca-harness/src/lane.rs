use tca_session::SessionManager;

pub struct Lane {
    pub id: String,
    pub session: SessionManager,
}

impl Lane {
    pub fn new(id: impl Into<String>, session: SessionManager) -> Self {
        Self {
            id: id.into(),
            session,
        }
    }

    pub fn main(session: SessionManager) -> Self {
        Self::new("main", session)
    }

    // Stub for future navigation
    pub fn not_yet_navigation(&self) -> anyhow::Result<()> {
        anyhow::bail!("not yet: navigation")
    }
}
