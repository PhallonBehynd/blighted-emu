-- SPDX-License-Identifier: AGPL-3.0-or-later
-- The recovery code of a password account: with it a player who forgot the username or the
-- password sets a new one in the launcher. Only the keyed hash of the code is stored
-- (HMAC-SHA256, as in 0012). An account has one code; a new or used one replaces it.
CREATE TABLE account_password_recovery (
    account_id UUID PRIMARY KEY REFERENCES account (account_id) ON DELETE CASCADE,
    code_key BYTEA NOT NULL UNIQUE,
    made_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
