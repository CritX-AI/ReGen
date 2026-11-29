.. _REQ-SRS:

Software requirements
=====================

.. req::
   :id: REQ-R01
   :scope: isolated host demonstrator
   :status: host-tested; target qualification open

   Reject repeated or backward acquisition sequences despite a valid packet CRC.

.. req::
   :id: REQ-R02
   :scope: isolated host demonstrator
   :status: host-tested; target qualification open

   Accept only present, CRC-valid, qualified samples with age at most 100 ms and forward sequence progress.

.. req::
   :id: REQ-R03
   :scope: isolated host demonstrator
   :status: host-tested; target qualification open

   Require three consecutive accepted primary frames before returning to the primary source.

.. req::
   :id: REQ-R04
   :scope: isolated host demonstrator
   :status: host-tested; target qualification open

   Request safe mode at 500 ms continuous hold and latch the request until controlled initialization.

.. req::
   :id: REQ-R05
   :scope: isolated host demonstrator
   :status: host-tested; target qualification open

   Handle counter wrap within documented half-range timing and ordering assumptions.

.. req::
   :id: REQ-R06
   :scope: isolated host demonstrator
   :status: host-tested; target qualification open

   Reject all invalid combinations of presence, CRC and qualification flags.

.. req::
   :id: REQ-R07
   :scope: isolated host demonstrator
   :status: host-tested; target qualification open

   Prevent candidate activation until authenticity, digest, compatibility, evidence, safe-window, dual-authorization and fallback gates succeed.

.. req::
   :id: REQ-R08
   :scope: isolated host demonstrator
   :status: host-tested; target qualification open

   Retain installed version during trial; commit after three healthy windows, or request rollback on health or identity failure.

.. req::
   :id: REQ-R09
   :scope: deterministic Python causal toy model, not actual flight driver
   :status: host-tested; real driver diagnosis open

   Demonstrate that a poll before DMA completion can replay a valid old acquisition and that explicit ownership rejects that modeled schedule.

.. _REQ-EVD:

Recorded runs
=============

.. run::
   :id: run-00001
   :domain: input
   :started_utc: 2026-11-06T19:32:19.638795+00:00
   :completed_utc: 2026-11-06T19:32:19.816628+00:00
   :exit_code: 0
   :status: passed

.. _REQ-VER:

Verification cases
==================

.. test::
   :id: test_replay_failover_recovery
   :verifies: REQ-R01; REQ-R03
   :passed: run-00001

.. test::
   :id: test_boundaries_quality_order
   :verifies: REQ-R01; REQ-R02
   :passed: run-00001

.. test::
   :id: test_wrap_and_latched_safe
   :verifies: REQ-R04; REQ-R05
   :passed: run-00001

.. test::
   :id: test_exhaustive_invalid_inputs
   :verifies: REQ-R06
   :passed: run-00001

.. test::
   :id: test_deployment_gates
   :verifies: REQ-R07; REQ-R08
   :passed: run-00001

.. test::
   :id: test_failed_trial_rolls_back
   :verifies: REQ-R08
   :passed: run-00001

.. test::
   :id: test_descriptor_interleaving
   :verifies: REQ-R09
   :passed: run-00001
