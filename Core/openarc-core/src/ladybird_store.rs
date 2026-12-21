//! Ladybird keeps downloads and site data in the same database. Only open this
//! database while the engine is stopped and its file system store is locked.

use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, config::DbConfig};

pub fn clear_site_data(database: &Path) -> rusqlite::Result<()> {
    let mut connection =
        Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    clear_tables(&mut connection)
}

fn clear_tables(connection: &mut Connection) -> rusqlite::Result<()> {
    // A restored database must not make a delete cascade into an unrelated table.
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_FKEY, false)?;
    connection.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA secure_delete = ON;")?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Exclusive)?;
    let version = |store: &str| {
        tx.query_row("SELECT version FROM SchemaVersions WHERE store = ?1", [store], |row| row.get::<_, i64>(0))
            .optional()
    };
    // Check the migrations in LibWebView before changing any rows. Earlier hosts
    // had no persistent service workers. Never rewrite a newer schema.
    let workers = version("ServiceWorkers")?;
    if version("Cookies")? != Some(3)
        || version("WebStorage")? != Some(2)
        || version("HSTSPolicies")? != Some(1)
        || version("IndexedDB")? != Some(1)
        || !matches!(workers, None | Some(1))
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    tx.execute_batch(
        "DELETE FROM Cookies;
         DELETE FROM WebStorage;
         DELETE FROM HSTSPolicies;
         DELETE FROM IndexedDBRecords;
         DELETE FROM IndexedDBDatabases;",
    )?;
    if workers.is_some() {
        tx.execute_batch(
            "DELETE FROM ServiceWorkerCacheItems;
             DELETE FROM ServiceWorkerCaches;
             DELETE FROM ServiceWorkerScriptResources;
             DELETE FROM ServiceWorkers;
             DELETE FROM ServiceWorkerRegistrations;",
        )?;
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(workers: bool) -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(
            "CREATE TABLE SchemaVersions(store TEXT PRIMARY KEY, version INTEGER);
             INSERT INTO SchemaVersions VALUES ('Cookies',3), ('WebStorage',2), ('HSTSPolicies',1), ('IndexedDB',1), ('Downloads',4);
             CREATE TABLE Downloads(id INTEGER);
             INSERT INTO Downloads VALUES (42);
             CREATE TABLE Cookies(id INTEGER);
             INSERT INTO Cookies VALUES (1);
             CREATE TRIGGER unexpected AFTER DELETE ON Cookies BEGIN DELETE FROM Downloads; END;
             CREATE TABLE WebStorage(id INTEGER);
             CREATE TABLE HSTSPolicies(id INTEGER);
             CREATE TABLE IndexedDBRecords(id INTEGER);
             CREATE TABLE IndexedDBDatabases(id INTEGER);"
        ).unwrap();
        if workers {
            connection
                .execute_batch(
                    "INSERT INTO SchemaVersions VALUES ('ServiceWorkers',1);
                 CREATE TABLE ServiceWorkerCacheItems(id INTEGER);
                 INSERT INTO ServiceWorkerCacheItems VALUES (1);
                 CREATE TABLE ServiceWorkerCaches(id INTEGER);
                 CREATE TABLE ServiceWorkerScriptResources(id INTEGER);
                 CREATE TABLE ServiceWorkers(id INTEGER);
                 CREATE TABLE ServiceWorkerRegistrations(id INTEGER);",
                )
                .unwrap();
        }
        connection
    }

    fn count(connection: &Connection, table: &str) -> u32 {
        connection.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0)).unwrap()
    }

    #[test]
    fn downloads_and_versions_survive_on_both_host_schemas() {
        for workers in [false, true] {
            let mut connection = fixture(workers);
            clear_tables(&mut connection).unwrap();
            assert_eq!(count(&connection, "Cookies"), 0);
            if workers {
                assert_eq!(count(&connection, "ServiceWorkerCacheItems"), 0);
            }
            assert_eq!(count(&connection, "Downloads"), 1);
            assert_eq!(count(&connection, "SchemaVersions"), 5 + u32::from(workers));
        }
    }

    #[test]
    fn malformed_or_newer_databases_are_unchanged() {
        for sql in ["UPDATE SchemaVersions SET version = 9 WHERE store = 'Cookies'", "DROP TABLE ServiceWorkers"] {
            let mut connection = fixture(true);
            connection.execute_batch(sql).unwrap();
            assert!(clear_tables(&mut connection).is_err());
            assert_eq!(count(&connection, "Cookies"), 1);
            assert_eq!(count(&connection, "ServiceWorkerCacheItems"), 1);
            assert_eq!(count(&connection, "Downloads"), 1);
        }
    }
}
