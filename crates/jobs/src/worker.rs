//! BL4534: Worker pool that dequeues and executes jobs concurrently.
//!
//! Each worker runs in its own tokio task, polling `dequeue()` with a short sleep
//! when no work is available. The handler registry maps job `kind` strings to async
//! functions that receive the job payload and return success or an error message.

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::{complete, dequeue, fail, Job, JobsError};

/// A job handler: an async function that processes a job's payload.
/// Returns `Ok(())` on success or `Err(message)` to trigger a retry/failure.
pub type HandlerFn = Arc<
    dyn Fn(
            Job,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = std::result::Result<(), String>> + Send>,
        > + Send
        + Sync,
>;

/// Registry of job handlers keyed by `kind`.
#[derive(Clone)]
pub struct HandlerRegistry {
    inner: Arc<RwLock<HashMap<String, HandlerFn>>>,
}

impl HandlerRegistry {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Register a handler for a job kind.
    pub async fn register<F, Fut>(&self, kind: impl Into<String>, handler: F)
    where
        F: Fn(Job) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = std::result::Result<(), String>> + Send + 'static,
    {
        let kind = kind.into();
        let wrapped: HandlerFn = Arc::new(move |job| Box::pin(handler(job)));
        self.inner.write().await.insert(kind, wrapped);
    }

    /// Look up a handler by kind.
    pub async fn get(&self, kind: &str) -> Option<HandlerFn> {
        self.inner.read().await.get(kind).cloned()
    }
}

impl Default for HandlerRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Configuration for the worker pool.
#[derive(Debug, Clone)]
pub struct WorkerConfig {
    /// Number of concurrent worker tasks.
    pub concurrency: usize,
    /// Seconds to sleep when no jobs are available (avoids busy-looping).
    pub poll_interval_secs: u64,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            concurrency: 4,
            poll_interval_secs: 2,
        }
    }
}

/// Start the worker pool. Returns a vector of join handles (one per worker).
/// Workers run until cancelled via their JoinHandle or the tokio runtime shuts down.
pub fn start(
    pool: sqlx::PgPool,
    registry: HandlerRegistry,
    config: WorkerConfig,
) -> Vec<tokio::task::JoinHandle<()>> {
    let mut handles = Vec::with_capacity(config.concurrency);
    for worker_id in 0..config.concurrency {
        let pool = pool.clone();
        let registry = registry.clone();
        let interval = config.poll_interval_secs;
        handles.push(tokio::spawn(async move {
            tracing::info!(worker_id, "job worker started");
            loop {
                match dequeue(&pool).await {
                    Ok(Some(job)) => {
                        let job_id = job.id;
                        let kind = job.kind.clone();
                        tracing::debug!(worker_id, %job_id, kind = %kind, "dequeued job");
                        if let Some(handler) = registry.get(&kind).await {
                            match handler(job).await {
                                Ok(()) => {
                                    if let Err(e) = complete(&pool, job_id).await {
                                        tracing::error!(worker_id, %job_id, error = %e, "failed to mark job completed");
                                    }
                                }
                                Err(err_msg) => {
                                    if let Err(e) = fail(&pool, job_id, &err_msg).await {
                                        tracing::error!(worker_id, %job_id, error = %e, "failed to record job failure");
                                    }
                                }
                            }
                        } else {
                            let msg = format!("no handler registered for job kind '{kind}'");
                            tracing::warn!(worker_id, %job_id, kind = %kind, "{}", msg);
                            if let Err(e) = fail(&pool, job_id, &msg).await {
                                tracing::error!(worker_id, %job_id, error = %e, "failed to record missing-handler failure");
                            }
                        }
                    }
                    Ok(None) => {
                        tokio::time::sleep(std::time::Duration::from_secs(interval)).await;
                    }
                    Err(JobsError::Db(e)) => {
                        tracing::error!(worker_id, error = %e, "dequeue failed, backing off");
                        tokio::time::sleep(std::time::Duration::from_secs(interval * 5)).await;
                    }
                    Err(e) => {
                        tracing::error!(worker_id, error = %e, "unexpected dequeue error");
                        tokio::time::sleep(std::time::Duration::from_secs(interval)).await;
                    }
                }
            }
        }));
    }
    handles
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BL4534: handler registry stores and retrieves handlers by kind.
    #[tokio::test]
    async fn bl4534_handler_registry_register_and_get() {
        let reg = HandlerRegistry::new();
        reg.register("test_job", |_job| async { Ok(()) }).await;
        assert!(reg.get("test_job").await.is_some());
        assert!(reg.get("nonexistent").await.is_none());
    }

    /// BL4534: default worker config has sensible defaults.
    #[test]
    fn bl4534_worker_config_defaults() {
        let cfg = WorkerConfig::default();
        assert_eq!(cfg.concurrency, 4);
        assert_eq!(cfg.poll_interval_secs, 2);
    }
}
