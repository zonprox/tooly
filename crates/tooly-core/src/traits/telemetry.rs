use crate::BoxFuture;
use crate::models::TelemetrySnapshot;
use tokio_util::sync::CancellationToken;

pub trait SystemTelemetryService: Send + Sync {
    fn get_snapshot_async<'a>(&'a self, ct: CancellationToken) -> BoxFuture<'a, TelemetrySnapshot>;
}
