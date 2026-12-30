// SPDX-License-Identifier: AGPL-3.0-or-later
//! Character names (global database) and characters (world databases), M2 spec section 7.
//! `nw-login` checks names, reserves the name first, then inserts the world row, and releases
//! the name when the insert fails.

use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{DbError, is_unique_violation};
use crate::progression::from_column;
use crate::social_graph::LEVEL_FIELD;
use crate::{Character, NewCharacter};

const CHARACTER_NAME_PKEY: &str = "character_name_pkey";

type CharacterRow = (
    Uuid,
    Uuid,
    String,
    serde_json::Value,
    i64,
    i64,
    Option<Vec<i32>>,
    i64,
);

/// The level is the one the social save keeps from the character's last time online. The last
/// play time is its newest position save (every 10 s in the world and at a departure), its
/// creation before its first time in the world.
const CHARACTER_COLUMNS: &str = "character_id, account_id, name, appearance, \
     CAST(EXTRACT(EPOCH FROM created_at) AS BIGINT), \
     COALESCE((SELECT social.level FROM character_social social \
               WHERE social.character_id = player_character.character_id), 0), \
     published_look, \
     CAST(EXTRACT(EPOCH FROM COALESCE(position_saved_at, created_at)) AS BIGINT)";

fn character_from_row(
    (id, account_id, name, appearance, created_at_unix, level, published_look, last_played_unix): CharacterRow,
) -> Result<Character, DbError> {
    Ok(Character {
        id,
        account_id,
        name,
        appearance,
        created_at_unix,
        level: from_column(level, LEVEL_FIELD)?,
        published_look: published_look.map(|look| look.into_iter().map(crc_of_column).collect()),
        last_played_unix,
    })
}

/// A CRC-32 stored as its signed 32-bit bit pattern.
#[allow(
    clippy::cast_sign_loss,
    reason = "the column keeps the CRC's bit pattern"
)]
const fn crc_of_column(value: i32) -> u32 {
    value as u32
}

/// A CRC-32 as its signed 32-bit bit pattern.
#[allow(
    clippy::cast_possible_wrap,
    reason = "the column keeps the CRC's bit pattern"
)]
const fn column_of_crc(crc: u32) -> i32 {
    crc as i32
}

/// Saves the armor look the character select screen shows for `character_id`
/// ([`Character::published_look`]).
pub async fn save_published_look(
    world: &PgPool,
    character_id: Uuid,
    look: &[u32],
) -> Result<(), DbError> {
    let column: Vec<i32> = look.iter().copied().map(column_of_crc).collect();
    sqlx::query("UPDATE player_character SET published_look = $2 WHERE character_id = $1")
        .bind(character_id)
        .bind(column)
        .execute(world)
        .await?;
    Ok(())
}

/// The key of the stored appearance (`player_character.appearance`) that holds the look a
/// barber change gave the character: its twelve look list positions in `PlayerLook` child order.
/// Without it the look is the one of the creation settings.
pub const CHANGED_LOOK_KEY: &str = "ChangedLook";

/// Saves `look`, the twelve look list positions a barber change gave `character_id`, in its
/// stored appearance under [`CHANGED_LOOK_KEY`].
pub async fn save_changed_look(
    world: &PgPool,
    character_id: Uuid,
    look: &[u8],
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE player_character SET appearance = jsonb_set(appearance, $2, $3) \
         WHERE character_id = $1",
    )
    .bind(character_id)
    .bind(vec![CHANGED_LOOK_KEY])
    .bind(serde_json::json!(look))
    .execute(world)
    .await?;
    Ok(())
}

/// Reserves `name` (compared in lower case) for a character in `world_id`.
pub async fn reserve_character_name(
    global: &PgPool,
    name: &str,
    world_id: Uuid,
    character_id: Uuid,
) -> Result<(), DbError> {
    let inserted = sqlx::query(
        "INSERT INTO character_name (name_key, world_id, character_id) VALUES ($1, $2, $3)",
    )
    .bind(name.to_lowercase())
    .bind(world_id)
    .bind(character_id)
    .execute(global)
    .await;
    match inserted {
        Ok(_) => Ok(()),
        Err(error) if is_unique_violation(&error, CHARACTER_NAME_PKEY) => {
            Err(DbError::DuplicateCharacterName)
        }
        Err(error) => Err(error.into()),
    }
}

/// Whether `name` (compared in lower case) belongs to a character in any world.
pub async fn character_name_taken(global: &PgPool, name: &str) -> Result<bool, DbError> {
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM character_name WHERE name_key = $1)")
            .bind(name.to_lowercase())
            .fetch_one(global)
            .await?;
    Ok(taken)
}

/// Frees the name of a character.
pub async fn release_character_name(global: &PgPool, character_id: Uuid) -> Result<(), DbError> {
    sqlx::query("DELETE FROM character_name WHERE character_id = $1")
        .bind(character_id)
        .execute(global)
        .await?;
    Ok(())
}

/// What [`order_rename`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameOrder {
    /// The character may choose a new name in the main menu now.
    Ordered,
    /// It has a name change that it has not used yet.
    Unused,
    /// Its last new name is too recent: the days left.
    Wait(i64),
}

/// What [`rename_character`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameOutcome {
    /// The character has its new name.
    Renamed,
    /// It keeps its name: the player typed the old one. The days do not start again.
    Kept,
    /// Another character has the name.
    Taken,
    /// The character has no name change to use.
    NotOrdered,
}

/// The table of the name changes, this server's own: made by the call that first writes it and
/// not by a migration, so a server program of before still starts on the database.
async fn make_rename_table(global: &PgPool) -> Result<(), DbError> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS character_rename \
         (character_id UUID PRIMARY KEY, ordered BOOLEAN NOT NULL, renamed_at TIMESTAMPTZ)",
    )
    .execute(global)
    .await?;
    Ok(())
}

/// Gives character `character_id` one name change (the store's free token), at most one new
/// name every `every_days` days.
pub async fn order_rename(
    global: &PgPool,
    character_id: Uuid,
    every_days: i32,
) -> Result<RenameOrder, DbError> {
    make_rename_table(global).await?;
    let row: Option<(bool, i64)> = sqlx::query_as(
        "SELECT ordered, CAST(COALESCE(CEIL(EXTRACT(EPOCH FROM \
             renamed_at + make_interval(days => $2) - now()) / 86400), 0) AS BIGINT) \
         FROM character_rename WHERE character_id = $1",
    )
    .bind(character_id)
    .bind(every_days)
    .fetch_optional(global)
    .await?;
    match row {
        Some((true, _)) => return Ok(RenameOrder::Unused),
        Some((false, days_left)) if days_left > 0 => return Ok(RenameOrder::Wait(days_left)),
        _ => {}
    }
    sqlx::query(
        "INSERT INTO character_rename (character_id, ordered) VALUES ($1, TRUE) \
         ON CONFLICT (character_id) DO UPDATE SET ordered = TRUE",
    )
    .bind(character_id)
    .execute(global)
    .await?;
    Ok(RenameOrder::Ordered)
}

/// Those of `characters` that have a name change to use.
pub async fn renames_ordered(global: &PgPool, characters: &[Uuid]) -> Result<Vec<Uuid>, DbError> {
    let made: bool = sqlx::query_scalar("SELECT to_regclass('character_rename') IS NOT NULL")
        .fetch_one(global)
        .await?;
    if !made || characters.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_scalar(
        "SELECT character_id FROM character_rename WHERE ordered AND character_id = ANY($1)",
    )
    .bind(characters)
    .fetch_all(global)
    .await?)
}

/// Gives character `character_id` the name `name` (its form is checked by the caller), when it
/// has a name change to use; the name change is used up.
pub async fn rename_character(
    global: &PgPool,
    world: &PgPool,
    character_id: Uuid,
    name: &str,
) -> Result<RenameOutcome, DbError> {
    if renames_ordered(global, &[character_id]).await?.is_empty() {
        return Ok(RenameOutcome::NotOrdered);
    }
    let mut tx = global.begin().await?;
    // One of two requests at once waits here, then finds the name change used.
    let used = sqlx::query(
        "UPDATE character_rename SET ordered = FALSE WHERE character_id = $1 AND ordered",
    )
    .bind(character_id)
    .execute(&mut *tx)
    .await?;
    if used.rows_affected() == 0 {
        return Ok(RenameOutcome::NotOrdered);
    }
    let old: Option<String> =
        sqlx::query_scalar("SELECT name FROM player_character WHERE character_id = $1")
            .bind(character_id)
            .fetch_optional(world)
            .await?;
    let Some(old) = old else {
        return Ok(RenameOutcome::NotOrdered);
    };
    if old == name {
        tx.commit().await?;
        return Ok(RenameOutcome::Kept);
    }
    let reserved = sqlx::query("UPDATE character_name SET name_key = $2 WHERE character_id = $1")
        .bind(character_id)
        .bind(name.to_lowercase())
        .execute(&mut *tx)
        .await;
    match reserved {
        Ok(done) if done.rows_affected() == 0 => return Ok(RenameOutcome::NotOrdered),
        Ok(_) => {}
        Err(error) if is_unique_violation(&error, CHARACTER_NAME_PKEY) => {
            return Ok(RenameOutcome::Taken);
        }
        Err(error) => return Err(error.into()),
    }
    sqlx::query("UPDATE character_rename SET renamed_at = now() WHERE character_id = $1")
        .bind(character_id)
        .execute(&mut *tx)
        .await?;
    // The world row last: when it fails, the reservation rolls back.
    sqlx::query(
        "UPDATE player_character SET name = $2, \
         appearance = jsonb_set(appearance, '{Name}', to_jsonb($2::text), FALSE) \
         WHERE character_id = $1",
    )
    .bind(character_id)
    .bind(name)
    .execute(world)
    .await?;
    tx.commit().await?;
    Ok(RenameOutcome::Renamed)
}

/// Inserts a character into a world database.
pub async fn insert_character(world: &PgPool, new: &NewCharacter) -> Result<Character, DbError> {
    let row: CharacterRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO player_character (character_id, account_id, name, appearance) \
         VALUES ($1, $2, $3, $4) RETURNING {CHARACTER_COLUMNS}"
    )))
    .bind(new.id)
    .bind(new.account_id)
    .bind(&new.name)
    .bind(&new.appearance)
    .fetch_one(world)
    .await?;
    character_from_row(row)
}

/// Deletes the character `character_id` of `account_id` from a world database, with its saved
/// position. Returns whether the account had that character.
pub async fn delete_character(
    world: &PgPool,
    account_id: Uuid,
    character_id: Uuid,
) -> Result<bool, DbError> {
    let deleted =
        sqlx::query("DELETE FROM player_character WHERE character_id = $1 AND account_id = $2")
            .bind(character_id)
            .bind(account_id)
            .execute(world)
            .await?;
    Ok(deleted.rows_affected() > 0)
}

/// The characters of one account in one world, oldest first.
pub async fn characters_for_account(
    world: &PgPool,
    account_id: Uuid,
) -> Result<Vec<Character>, DbError> {
    let rows: Vec<CharacterRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CHARACTER_COLUMNS} FROM player_character \
         WHERE account_id = $1 ORDER BY created_at, character_id"
    )))
    .bind(account_id)
    .fetch_all(world)
    .await?;
    rows.into_iter().map(character_from_row).collect()
}

/// One character of a world database.
pub async fn character_by_id(
    world: &PgPool,
    character_id: Uuid,
) -> Result<Option<Character>, DbError> {
    let row: Option<CharacterRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CHARACTER_COLUMNS} FROM player_character WHERE character_id = $1"
    )))
    .bind(character_id)
    .fetch_optional(world)
    .await?;
    row.map(character_from_row).transpose()
}

#[cfg(all(test, feature = "infra"))]
mod tests {
    use super::*;
    use crate::migrate::{GLOBAL_MIGRATOR, WORLD_MIGRATOR};
    use crate::test_db::with_test_schema;

    const NAME: &str = "Ada";

    fn new_character(account_id: Uuid) -> NewCharacter {
        NewCharacter {
            id: Uuid::new_v4(),
            account_id,
            name: NAME.to_owned(),
            appearance: serde_json::json!({"face": 3}),
        }
    }

    #[tokio::test]
    async fn names_are_unique_over_worlds_and_case() {
        let (first, other_world, other_case, after_release) = with_test_schema(async |pool| {
            GLOBAL_MIGRATOR.run(pool).await.expect("migrate");
            assert!(!character_name_taken(pool, NAME).await.expect("free"));
            let id = Uuid::new_v4();
            let first = reserve_character_name(pool, NAME, Uuid::new_v4(), id).await;
            assert!(character_name_taken(pool, "ADA").await.expect("taken"));
            let other_world =
                reserve_character_name(pool, NAME, Uuid::new_v4(), Uuid::new_v4()).await;
            let other_case =
                reserve_character_name(pool, "ADA", Uuid::new_v4(), Uuid::new_v4()).await;
            release_character_name(pool, id).await.expect("release");
            let after_release =
                reserve_character_name(pool, NAME, Uuid::new_v4(), Uuid::new_v4()).await;
            (first, other_world, other_case, after_release)
        })
        .await;
        assert!(first.is_ok());
        assert!(matches!(other_world, Err(DbError::DuplicateCharacterName)));
        assert!(matches!(other_case, Err(DbError::DuplicateCharacterName)));
        assert!(after_release.is_ok());
    }

    #[tokio::test]
    async fn a_name_change_is_used_once_and_waits_for_the_next() {
        const DAYS: i32 = 30;
        with_test_schema(async |global| {
            GLOBAL_MIGRATOR.run(global).await.expect("migrate");
            with_test_schema(async |world| {
                WORLD_MIGRATOR.run(world).await.expect("migrate");
                let new = new_character(Uuid::new_v4());
                insert_character(world, &new).await.expect("insert");
                for (name, id) in [(NAME, new.id), ("Bob", Uuid::new_v4())] {
                    reserve_character_name(global, name, Uuid::new_v4(), id)
                        .await
                        .expect("reserve");
                }
                let order = async || order_rename(global, new.id, DAYS).await.expect("order");
                let rename = async |name| {
                    rename_character(global, world, new.id, name)
                        .await
                        .expect("rename")
                };
                let ordered = async || {
                    let of = [new.id, Uuid::new_v4()];
                    renames_ordered(global, &of).await.expect("list")
                };
                assert!(ordered().await.is_empty(), "no table yet");
                assert_eq!(rename("Mary Sue").await, RenameOutcome::NotOrdered);
                assert_eq!(order().await, RenameOrder::Ordered);
                assert_eq!(order().await, RenameOrder::Unused);
                assert_eq!(ordered().await, [new.id]);
                assert_eq!(rename("BOB").await, RenameOutcome::Taken);
                assert_eq!(ordered().await, [new.id], "still to use");
                assert_eq!(rename(NAME).await, RenameOutcome::Kept);
                assert!(ordered().await.is_empty());
                assert_eq!(
                    order().await,
                    RenameOrder::Ordered,
                    "a kept name costs no days"
                );
                assert_eq!(rename("Mary Sue").await, RenameOutcome::Renamed);
                let stored = character_by_id(world, new.id).await.expect("read");
                assert_eq!(stored.expect("there").name, "Mary Sue");
                assert!(!character_name_taken(global, NAME).await.expect("free"));
                assert!(
                    character_name_taken(global, "mary sue")
                        .await
                        .expect("held")
                );
                assert_eq!(rename("Other").await, RenameOutcome::NotOrdered);
                assert_eq!(order().await, RenameOrder::Wait(i64::from(DAYS)));
                sqlx::query("UPDATE character_rename SET renamed_at = now() - interval '31 days'")
                    .execute(global)
                    .await
                    .expect("age");
                assert_eq!(order().await, RenameOrder::Ordered);
            })
            .await;
        })
        .await;
    }

    #[tokio::test]
    async fn characters_are_listed_per_account() {
        let (inserted, listed, other, loaded) = with_test_schema(async |pool| {
            WORLD_MIGRATOR.run(pool).await.expect("migrate");
            let account = Uuid::new_v4();
            let inserted = insert_character(pool, &new_character(account))
                .await
                .expect("insert");
            let listed = characters_for_account(pool, account).await.expect("list");
            let other = characters_for_account(pool, Uuid::new_v4())
                .await
                .expect("other");
            let loaded = character_by_id(pool, inserted.id).await.expect("load");
            (inserted, listed, other, loaded)
        })
        .await;
        assert_eq!(inserted.name, NAME);
        assert_eq!(inserted.level, 0, "a new character has no saved level");
        assert_eq!(inserted.appearance, serde_json::json!({"face": 3}));
        assert_eq!(listed, vec![inserted.clone()]);
        assert!(other.is_empty());
        assert_eq!(loaded, Some(inserted));
    }

    #[tokio::test]
    async fn the_last_play_time_is_the_newest_position_save() {
        /// 2027-01-01 00:00:00.200 UTC.
        const SAVED_AT_MS: u64 = 1_798_761_600_200;
        const SAVED_AT_UNIX: i64 = 1_798_761_600;
        let (inserted, after) = with_test_schema(async |pool| {
            WORLD_MIGRATOR.run(pool).await.expect("migrate");
            let inserted = insert_character(pool, &new_character(Uuid::new_v4()))
                .await
                .expect("insert");
            let position = crate::SavedPosition {
                level: "newworld_vitaeeterna".to_owned(),
                x: 1.0,
                y: 2.0,
                z: 3.0,
                yaw: 0.0,
                saved_at_ms: SAVED_AT_MS,
            };
            crate::save_character_position(pool, inserted.id, &position)
                .await
                .expect("save");
            let after = character_by_id(pool, inserted.id)
                .await
                .expect("load")
                .expect("character");
            (inserted, after)
        })
        .await;
        assert_eq!(
            inserted.last_played_unix, inserted.created_at_unix,
            "before its first time in the world it counts from its creation"
        );
        assert_eq!(after.last_played_unix, SAVED_AT_UNIX);
    }

    #[tokio::test]
    async fn the_published_look_is_saved_with_the_crc_bit_patterns() {
        /// `m_Archetype_Sellsword_gloves` and `m_DynastyWarriorHeavy_Chest`: one above i32::MAX.
        const LOOK: [u32; 5] = [0, 0x49ee_1aec, 0xc3d5_0a8f, 0, 0];
        let (before, after) = with_test_schema(async |pool| {
            WORLD_MIGRATOR.run(pool).await.expect("migrate");
            let inserted = insert_character(pool, &new_character(Uuid::new_v4()))
                .await
                .expect("insert");
            // Local add-on: the look with the five dyes behind the five items.
            let dyed = [LOOK, [0, 7, 0, 7, 0]].concat();
            save_published_look(pool, inserted.id, &dyed)
                .await
                .expect("save with dyes");
            let loaded = character_by_id(pool, inserted.id).await.expect("load");
            assert_eq!(loaded.and_then(|c| c.published_look), Some(dyed));
            save_published_look(pool, inserted.id, &LOOK)
                .await
                .expect("save");
            let after = character_by_id(pool, inserted.id).await.expect("load");
            (
                inserted.published_look,
                after.and_then(|c| c.published_look),
            )
        })
        .await;
        assert_eq!(before, None, "a new character has no published look");
        assert_eq!(after, Some(LOOK.to_vec()));
    }

    #[tokio::test]
    async fn a_changed_look_is_saved_in_the_appearance_beside_the_creation_settings() {
        /// The look after the first retail barber change: female, race 28.
        const LOOK: [u8; 12] = [1, 28, 0, 0, 0, 26, 27, 0, 0, 0, 0, 4];
        let (created, changed) = with_test_schema(async |pool| {
            WORLD_MIGRATOR.run(pool).await.expect("migrate");
            let inserted = insert_character(pool, &new_character(Uuid::new_v4()))
                .await
                .expect("insert");
            save_changed_look(pool, inserted.id, &LOOK)
                .await
                .expect("save");
            let after = character_by_id(pool, inserted.id)
                .await
                .expect("load")
                .expect("the character");
            (inserted.appearance, after.appearance)
        })
        .await;
        assert_eq!(created.get(CHANGED_LOOK_KEY), None);
        assert_eq!(
            changed.get(CHANGED_LOOK_KEY),
            Some(&serde_json::json!(LOOK))
        );
        for (key, value) in created.as_object().expect("an object") {
            assert_eq!(changed.get(key), Some(value), "{key} stays");
        }
    }

    #[tokio::test]
    async fn the_level_is_the_one_saved_when_last_online() {
        const SAVED_LEVEL: u32 = 7;
        let (listed, loaded) = with_test_schema(async |pool| {
            WORLD_MIGRATOR.run(pool).await.expect("migrate");
            let account = Uuid::new_v4();
            let inserted = insert_character(pool, &new_character(account))
                .await
                .expect("insert");
            sqlx::query("INSERT INTO character_social (character_id, level) VALUES ($1, $2)")
                .bind(inserted.id)
                .bind(i64::from(SAVED_LEVEL))
                .execute(pool)
                .await
                .expect("social");
            let listed = characters_for_account(pool, account).await.expect("list");
            let loaded = character_by_id(pool, inserted.id).await.expect("load");
            (listed, loaded)
        })
        .await;
        assert_eq!(listed[0].level, SAVED_LEVEL);
        assert_eq!(loaded.map(|character| character.level), Some(SAVED_LEVEL));
    }
}
