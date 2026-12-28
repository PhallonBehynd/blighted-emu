// SPDX-License-Identifier: AGPL-3.0-or-later
//! The recovery code of a password account (global migration 0014). `nw-login` makes and hashes
//! the codes; this module only stores what it gets.

use sqlx::PgPool;
use uuid::Uuid;

use crate::error::DbError;

/// The username of password account `account` and whether it has a recovery code; `None` when
/// it has no password login.
///
/// # Errors
///
/// Returns [`DbError::Database`] when the query fails.
pub async fn recovery_state(
    pool: &PgPool,
    account: Uuid,
) -> Result<Option<(String, bool)>, DbError> {
    Ok(sqlx::query_as(
        "SELECT username, EXISTS (SELECT 1 FROM account_password_recovery AS code \
         WHERE code.account_id = password_login.account_id) \
         FROM password_login WHERE account_id = $1",
    )
    .bind(account)
    .fetch_optional(pool)
    .await?)
}

/// Stores the keyed hash of a new recovery code of `account` in place of the old one.
///
/// # Errors
///
/// Returns [`DbError::Database`] when the query fails.
pub async fn set_recovery_code(
    pool: &PgPool,
    account: Uuid,
    code_key: &[u8],
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO account_password_recovery (account_id, code_key) VALUES ($1, $2) \
         ON CONFLICT (account_id) DO UPDATE SET code_key = EXCLUDED.code_key, made_at = now()",
    )
    .bind(account)
    .bind(code_key)
    .execute(pool)
    .await?;
    Ok(())
}

/// The account whose recovery code has the keyed hash `code_key`.
///
/// # Errors
///
/// Returns [`DbError::Database`] when the query fails.
pub async fn recovery_account(pool: &PgPool, code_key: &[u8]) -> Result<Option<Uuid>, DbError> {
    Ok(
        sqlx::query_scalar("SELECT account_id FROM account_password_recovery WHERE code_key = $1")
            .bind(code_key)
            .fetch_optional(pool)
            .await?,
    )
}

/// Uses recovery code `old_key`: its account gets the password hash `password_hash` and the new
/// code `new_key`, and all its launcher sessions end. Returns its username, or `None` when the
/// code is not (or no longer) known; then nothing changes.
///
/// # Errors
///
/// Returns [`DbError::Database`] when a query fails.
pub async fn use_password_recovery(
    pool: &PgPool,
    old_key: &[u8],
    new_key: &[u8],
    password_hash: &str,
) -> Result<Option<String>, DbError> {
    let mut transaction = pool.begin().await?;
    let account: Option<Uuid> = sqlx::query_scalar(
        "UPDATE account_password_recovery SET code_key = $2, made_at = now() \
         WHERE code_key = $1 RETURNING account_id",
    )
    .bind(old_key)
    .bind(new_key)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(account) = account else {
        return Ok(None);
    };
    let username: Option<String> = sqlx::query_scalar(
        "UPDATE password_login SET password_hash = $2 WHERE account_id = $1 RETURNING username",
    )
    .bind(account)
    .bind(password_hash)
    .fetch_optional(&mut *transaction)
    .await?;
    if username.is_none() {
        return Ok(None);
    }
    sqlx::query("DELETE FROM launcher_session WHERE account_id = $1")
        .bind(account)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(username)
}
