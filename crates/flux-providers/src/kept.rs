//! What is loaded once for all who ask for it, and kept for a while.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flux_core::FluxResult;
use tokio::sync::OnceCell;

pub struct Kept<T> {
    age: Duration,
    most: usize,
    all: Mutex<Vec<(String, Instant, Arc<OnceCell<Arc<T>>>)>>,
}

impl<T> Kept<T> {
    /// Keeps the latest `most`, each for `age`.
    pub fn new(age: Duration, most: usize) -> Self {
        Self { age, most, all: Mutex::default() }
    }

    /// The one named `key`. Who asks while it loads waits for it; who asks for another does not.
    pub async fn get(&self, key: &str, load: impl Future<Output = FluxResult<T>>) -> FluxResult<Arc<T>> {
        let cell = {
            let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
            all.retain(|(_, at, _)| at.elapsed() < self.age);
            match all.iter().find(|(k, ..)| k == key) {
                Some((_, _, cell)) => cell.clone(),
                None => {
                    if all.len() >= self.most {
                        all.remove(0);
                    }
                    let cell = Arc::new(OnceCell::new());
                    all.push((key.to_string(), Instant::now(), cell.clone()));
                    cell
                }
            }
        };
        cell.get_or_try_init(|| async { load.await.map(Arc::new) }).await.cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flux_core::FluxError;

    #[tokio::test]
    async fn one_that_hangs_holds_up_no_other_and_a_failure_is_not_kept() {
        let kept = Kept::new(Duration::from_secs(60), 2);
        let hangs = kept.get("a", std::future::pending::<FluxResult<u32>>());
        let other = async {
            assert!(kept.get("b", async { Err(FluxError::NotFound(String::new())) }).await.is_err());
            assert_eq!(*kept.get("b", async { Ok(1) }).await.unwrap(), 1);
            *kept.get("b", async { Ok(2) }).await.unwrap()
        };
        tokio::select! {
            biased;
            _ = hangs => unreachable!(),
            got = other => assert_eq!(got, 1),
        }
    }
}
