/// Why a site gave no answer that can be used.
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    /// The site says the model or revision does not exist, or will not show
    /// it to this caller. Hugging Face answers 401 for both a missing and a
    /// private repository, so the two cannot be told apart.
    #[error("{repo} is not available on {site} (HTTP {status})")]
    NotAvailable {
        /// The model's name in the library.
        repo: String,
        /// What the site is called.
        site: &'static str,
        status: u16,
    },
    #[error("the model source answered HTTP {status} for {url}")]
    Status { status: u16, url: String },
    /// The site is busy or this caller has used up its requests for now.
    #[error("the model source asks to wait {seconds} seconds before the next request")]
    Busy { seconds: u64 },
    #[error("could not reach the model source: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("unexpected answer from the model source: {0}")]
    Malformed(String),
}

impl ProviderError {
    /// Whether trying again later may get another answer: the site was busy,
    /// out of reach, or failed on its side.
    pub fn is_temporary(&self) -> bool {
        match self {
            Self::Busy { .. } | Self::Transport(_) => true,
            Self::Status { status, .. } => *status >= 500 || *status == 429,
            Self::NotAvailable { .. } | Self::Malformed(_) => false,
        }
    }
}

/// [`ProviderError::is_temporary`] of any cause of `e`.
pub fn is_temporary(e: &anyhow::Error) -> bool {
    e.chain()
        .filter_map(|cause| cause.downcast_ref::<ProviderError>())
        .any(ProviderError::is_temporary)
}
