// SPDX-License-Identifier: Apache-2.0
#![no_main]
regen_fuzz::target!(|input: &[u8]| regen_fuzz::sql_dump(regen_db::dump::Engine::Postgres, input));
