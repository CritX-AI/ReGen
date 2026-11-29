// SPDX-License-Identifier: Apache-2.0
#![no_main]
use regen_formats::Profile;
regen_fuzz::target!(|bytes| regen_fuzz::document(Profile::CommonMark, bytes));
