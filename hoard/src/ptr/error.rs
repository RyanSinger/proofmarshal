use std::error;

use thiserror::Error;

use super::*;

/// An error that occurred while accessing data in a zone, carrying the zone ID for diagnostics.
#[derive(Debug, Error)]
#[error("zone error in zone {:?}: {:?}", .inner.id, .inner.kind)]
pub struct Error<ZoneId: fmt::Debug, ZoneError: error::Error> {
    inner: Box<Inner<ZoneId, ZoneError>>,
}

#[derive(Debug)]
struct Inner<ZoneId: fmt::Debug, ZoneError: error::Error> {
    id: ZoneId,
    kind: ErrorKind<ZoneError>,
}

/// The kind of error that occurred when accessing zone data.
#[derive(Debug)]
pub enum ErrorKind<ZoneError: error::Error> {
    /// The zone itself reported an error (e.g. I/O failure, out of bounds).
    Zone(ZoneError),
    /// The blob data could not be decoded.
    Decode(Box<dyn error::Error + 'static + Send>),
}

impl<Z, E> Error<Z, E>
where Z: fmt::Debug,
      E: error::Error + 'static + Send,
{
    /// Creates an error from a zone level error.
    pub fn from_zone_error(id: Z, err: E) -> Self {
        Self::new(id, ErrorKind::Zone(err))
    }

    /// Creates an error from a blob decode error.
    pub fn from_decode_error<E2>(id: Z, err: E2) -> Self
        where E2: error::Error + 'static + Send
    {
        Self::new(id, ErrorKind::Decode(Box::new(err)))
    }

    fn new(id: Z, kind: ErrorKind<E>) -> Self {
        let inner = Inner { id, kind };

        Self {
            inner: Box::new(inner),
        }
    }

    /// Returns the zone ID where the error occurred.
    pub fn zone_id(&self) -> &Z {
        &self.inner.id
    }

    /// Returns the kind of error that occurred.
    pub fn kind(&self) -> &ErrorKind<E> {
        &self.inner.kind
    }
}
