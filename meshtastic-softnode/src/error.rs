#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("cannot create config file {path}")]
    Create {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot write config file {path}")]
    Write {
        path: String,
        #[source]
        source: serde_yaml_ng::Error,
    },
    #[error("cannot open config file {path}")]
    Open {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot parse config file {path}")]
    Parse {
        path: String,
        #[source]
        source: serde_yaml_ng::Error,
    },
}

pub(crate) type Result<T> = std::result::Result<T, Error>;
