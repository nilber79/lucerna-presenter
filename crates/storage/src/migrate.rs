//! Schema versions and migrations. A migration is a pure function from the
//! JSON of version N to version N + 1; opening a file runs every migration
//! from its version up to [`CURRENT_VERSION`].

use serde_json::Value;

use crate::StorageError;

/// The file version this build writes and the newest it reads.
pub const CURRENT_VERSION: u64 = 3;

/// A migration from version `from` to `from + 1`.
pub(crate) struct Migration {
    pub from: u64,
    pub run: fn(Value) -> Result<Value, String>,
}

/// Every migration, oldest first.
pub(crate) const MIGRATIONS: &[Migration] = &[
    Migration {
        from: 1,
        run: designed_slides,
    },
    Migration {
        from: 2,
        run: rows_and_cues,
    },
];

/// Steps from older library file versions.
pub(crate) const LIBRARY_MIGRATIONS: &[Migration] = MIGRATIONS;

/// Version 2 added pictures, shapes, formatted words and slide fills.
/// Every new field has a default that matches how version 1 looked, so a
/// version 1 file needs no change; the version goes up so older builds
/// refuse files that hold the new kinds instead of dropping them.
fn designed_slides(value: Value) -> Result<Value, String> {
    Ok(value)
}

/// Version 3 added headings, action and playlist rows, cues on slides,
/// song details and kept arrangements. All of them default to "none".
fn rows_and_cues(value: Value) -> Result<Value, String> {
    Ok(value)
}

/// Brings `value` up to [`CURRENT_VERSION`] using `migrations`.
pub(crate) fn to_current(value: Value, migrations: &[Migration]) -> Result<Value, StorageError> {
    to_version(value, migrations, CURRENT_VERSION)
}

pub(crate) fn to_version(
    mut value: Value,
    migrations: &[Migration],
    target: u64,
) -> Result<Value, StorageError> {
    let mut version = schema_version(&value)?;
    if version > target {
        return Err(StorageError::TooNew {
            found: version,
            supported: target,
        });
    }
    while version < target {
        let migration = migrations
            .iter()
            .find(|m| m.from == version)
            .ok_or_else(|| StorageError::Corrupt(format!("no migration from version {version}")))?;
        value = (migration.run)(value).map_err(StorageError::Corrupt)?;
        version += 1;
        value["schema_version"] = Value::from(version);
    }
    Ok(value)
}

fn schema_version(value: &Value) -> Result<u64, StorageError> {
    value
        .get("schema_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| StorageError::Corrupt("missing schema_version".into()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A made-up version 0 that called items "entries", to prove the chain
    /// runs migrations in order and stamps the new version.
    fn rename_entries(mut value: Value) -> Result<Value, String> {
        let presentation = value
            .get_mut("presentation")
            .and_then(Value::as_object_mut)
            .ok_or("no presentation")?;
        let entries = presentation.remove("entries").ok_or("no entries")?;
        presentation.insert("items".into(), entries);
        Ok(value)
    }

    const TEST_MIGRATIONS: &[Migration] = &[Migration {
        from: 0,
        run: rename_entries,
    }];

    #[test]
    fn runs_migrations_up_to_the_target() {
        let old =
            json!({"schema_version": 0, "presentation": {"id": 1, "name": "Old", "entries": []}});
        let new = to_version(old, TEST_MIGRATIONS, 1).unwrap();
        assert_eq!(new["schema_version"], 1);
        assert!(new["presentation"]["items"].is_array());
        assert!(new["presentation"].get("entries").is_none());
    }

    #[test]
    fn a_failing_migration_is_reported() {
        let old = json!({"schema_version": 0, "presentation": {"id": 1, "name": "Old"}});
        let error = to_version(old, TEST_MIGRATIONS, 1).unwrap_err();
        assert!(matches!(error, StorageError::Corrupt(ref m) if m.contains("no entries")));
    }

    #[test]
    fn a_missing_migration_is_reported() {
        let old = json!({"schema_version": 0, "presentation": {}});
        assert!(matches!(
            to_version(old, &[], 1),
            Err(StorageError::Corrupt(_))
        ));
    }

    #[test]
    fn newer_files_are_refused() {
        let future = json!({"schema_version": 7, "presentation": {}});
        assert!(matches!(
            to_current(future, MIGRATIONS),
            Err(StorageError::TooNew {
                found: 7,
                supported: CURRENT_VERSION
            })
        ));
    }
}
