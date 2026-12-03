use std::fs;
use std::path::PathBuf;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;

use crate::services::traits::ServiceError;

#[derive(Serialize, Deserialize)]
struct CacheEntry<T> {
    stored_unix_sec: i64,
    ttl_sec: i64,
    payload: T,
}

#[derive(Clone)]
pub struct DiskCache {
    root: PathBuf,
}

impl DiskCache {
    pub fn new() -> Result<Self, ServiceError> {
        let proj = ProjectDirs::from("com", "HeliosClock", "Helios")
            .ok_or_else(|| ServiceError::Cache("unable to resolve platform cache directory".into()))?;
        let root = proj.cache_dir().to_path_buf();
        fs::create_dir_all(&root)
            .map_err(|e| ServiceError::Cache(format!("failed to create cache dir: {e}")))?;
        Ok(Self { root })
    }

    fn path_for_key(&self, key: &str) -> PathBuf {
        let safe: String = key
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .collect();
        self.root.join(format!("{safe}.json"))
    }

    pub fn get_fresh<T: DeserializeOwned>(&self, key: &str, now_unix_sec: i64) -> Option<T> {
        let entry: CacheEntry<T> = self.read_raw(key)?;
        if now_unix_sec - entry.stored_unix_sec <= entry.ttl_sec {
            Some(entry.payload)
        } else {
            None
        }
    }

    pub fn get_stale<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.read_raw::<T>(key).map(|e| e.payload)
    }

    fn read_raw<T: DeserializeOwned>(&self, key: &str) -> Option<CacheEntry<T>> {
        let path = self.path_for_key(key);
        let raw = fs::read_to_string(path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn put<T: Serialize>(
        &self,
        key: &str,
        payload: &T,
        stored_unix_sec: i64,
        ttl_sec: i64,
    ) -> Result<(), ServiceError> {
        let entry = CacheEntry {
            stored_unix_sec,
            ttl_sec,
            payload,
        };
        let serialized = serde_json::to_string(&entry)
            .map_err(|e| ServiceError::Parse(format!("cache serialize failed: {e}")))?;
        let path = self.path_for_key(key);
        fs::write(path, serialized)
            .map_err(|e| ServiceError::Cache(format!("cache write failed: {e}")))?;
        Ok(())
    }
}