//! A consistent copy of the service's database while it runs, and putting a
//! copy back.
//!
//! The copy is made with SQLite's `VACUUM INTO`, inside one read
//! transaction, so it is one moment of the ledger even while the service
//! keeps writing. Every copy is checked with `PRAGMA integrity_check` before
//! it is called good.

use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension};

/// What a backup or restore found in the copy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackupReport {
    pub bytes: u64,
    pub pools: u64,
    pub blocks: u64,
    pub order_events: u64,
}

fn count(connection: &Connection, table: &str) -> Result<u64, String> {
    let exists: Option<String> = connection
        .query_row(
            "SELECT name FROM sqlite_master WHERE type='table' AND name=?1",
            [table],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    if exists.is_none() {
        return Ok(0);
    }
    connection
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get::<_, i64>(0)
        })
        .map(|count| u64::try_from(count).unwrap_or(0))
        .map_err(|error| error.to_string())
}

/// Check a database file and say what it holds.
///
/// # Errors
/// When it cannot be opened or SQLite finds it damaged.
pub fn inspect(path: &Path) -> Result<BackupReport, String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| format!("cannot open {}: {error}", path.display()))?;
    let check: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    if check != "ok" {
        return Err(format!("{} is damaged: {check}", path.display()));
    }
    Ok(BackupReport {
        bytes: std::fs::metadata(path).map_or(0, |meta| meta.len()),
        pools: count(&connection, "sequencer_pools")?,
        blocks: count(&connection, "sequencer_blocks")?,
        order_events: count(&connection, "sequencer_order_events")?,
    })
}

fn copy_into(source: &Path, target: &Path) -> Result<(), String> {
    if target.exists() {
        return Err(format!(
            "{} already exists; nothing is overwritten",
            target.display()
        ));
    }
    let target_text = target
        .to_str()
        .ok_or("the target path is not text")?
        .to_owned();
    let connection = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| format!("cannot open {}: {error}", source.display()))?;
    connection
        .busy_timeout(std::time::Duration::from_secs(30))
        .map_err(|error| error.to_string())?;
    connection
        .execute("VACUUM INTO ?1", [target_text])
        .map_err(|error| format!("the copy failed: {error}"))?;
    Ok(())
}

/// Copy the running service's database to `target`, which must not exist,
/// and check the copy.
///
/// # Errors
/// When the copy cannot be made, the target exists, or the copy is damaged.
pub fn backup(database: &Path, target: &Path) -> Result<BackupReport, String> {
    copy_into(database, target)?;
    inspect(target)
}

/// Put a checked backup in place as a new database at `target`, which must
/// not exist: stop the service, move the old database aside, restore, start
/// the service on it.
///
/// # Errors
/// When the backup is damaged, the target exists, or the copy fails.
pub fn restore(backup_file: &Path, target: &Path) -> Result<BackupReport, String> {
    inspect(backup_file)?;
    copy_into(backup_file, target)?;
    inspect(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_is_a_checked_copy_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("absl-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let live = dir.join("live.sqlite3");
        {
            let connection = Connection::open(&live).unwrap();
            connection
                .execute_batch(
                    "PRAGMA journal_mode=WAL; CREATE TABLE sequencer_pools(pool_id BLOB); INSERT INTO sequencer_pools VALUES(x'01'), (x'02');",
                )
                .unwrap();
            // The service keeps the database open while the copy is made.
            let copy = dir.join("copy.sqlite3");
            let report = backup(&live, &copy).unwrap();
            assert_eq!(report.pools, 2);
            assert!(backup(&live, &copy).unwrap_err().contains("already exists"));
            let restored = dir.join("restored.sqlite3");
            assert_eq!(restore(&copy, &restored).unwrap().pools, 2);
        }
        let junk = dir.join("junk.sqlite3");
        std::fs::write(&junk, b"not a database at all, just bytes").unwrap();
        assert!(restore(&junk, &dir.join("never.sqlite3")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
