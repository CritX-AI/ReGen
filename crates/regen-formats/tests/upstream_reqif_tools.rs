// SPDX-License-Identifier: Apache-2.0
//! The ReqIF profile on the pinned suite `reqif-tools`: exports of requirements tools and Eclipse RMF
//! builds. A test target of its own, so that dropping the suite deletes one pin and this file. The
//! tests are those of `upstream_reqif.rs`, which reads the suite named after the target it is built in.
#![cfg(feature = "reqif")]
#[path = "upstream_reqif.rs"]
mod suite;
