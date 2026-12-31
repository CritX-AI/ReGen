.. _SETA-SRS:

Software requirements
=====================

.. req::
   :id: SETA-R01
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Processing shall remain disabled until a manual reset with an empty queue.

.. req::
   :id: SETA-R02
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Requested and measured rates shall be within 0 to 1000 items per second. A batch shall contain at most 150 items.

.. req::
   :id: SETA-R03
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Processing shall reserve capacity for the greater of the measured and requested rates.

.. req::
   :id: SETA-R04
   :scope: host-reference-model
   :status: implemented; target evidence pending

   An input age above 100 ms or a cycle time above 20 ms shall suspend processing.

.. req::
   :id: SETA-R05
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Invalid input shall suspend processing until a manual reset.

.. req::
   :id: SETA-R06
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Missing release approval, incompatible configuration or overdue maintenance shall inhibit processing and reset.

.. req::
   :id: SETA-R07
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Retirement shall prevent processing and reset for the lifetime of the gate instance.

.. req::
   :id: SETA-R08
   :scope: host-reference-model
   :status: implemented; target evidence pending

   The capacity function shall reject all input outside its declared domain.

.. req::
   :id: SETA-R09
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Published illustrative process metrics shall be reproducible from the supplied synthetic event ledger.

.. _SETA-EVD:

Recorded runs
=============

.. run::
   :id: set-a
   :domain: synthetic
   :started_utc: 2026-11-06T19:32:20.003520+00:00
   :completed_utc: 2026-11-06T19:32:20.134265+00:00
   :exit_code: 0
   :status: passed

.. _SETA-VER:

Verification cases
==================

.. test::
   :id: test_boot_inhibits_processing
   :verifies: SETA-R01
   :passed: set-a

.. test::
   :id: test_manual_reset_empty_queue
   :verifies: SETA-R01
   :passed: set-a

.. test::
   :id: test_rate_and_batch_boundary
   :verifies: SETA-R02
   :passed: set-a

.. test::
   :id: test_calculated_capacity
   :verifies: SETA-R03
   :passed: set-a

.. test::
   :id: test_capacity_boundary
   :verifies: SETA-R03
   :passed: set-a

.. test::
   :id: test_measured_rate_dominates_request
   :verifies: SETA-R03
   :passed: set-a

.. test::
   :id: test_monotonic_capacity
   :verifies: SETA-R03
   :passed: set-a

.. test::
   :id: test_stale_input_boundary
   :verifies: SETA-R04
   :passed: set-a

.. test::
   :id: test_deadline_miss
   :verifies: SETA-R04
   :passed: set-a

.. test::
   :id: test_no_automatic_restart
   :verifies: SETA-R05
   :passed: set-a

.. test::
   :id: test_malformed_fail_closed
   :verifies: SETA-R05
   :passed: set-a

.. test::
   :id: test_environment_interlocks
   :verifies: SETA-R05
   :passed: set-a

.. test::
   :id: test_release_compatibility_and_maintenance
   :verifies: SETA-R06
   :passed: set-a

.. test::
   :id: test_retirement_irreversible
   :verifies: SETA-R07
   :passed: set-a

.. test::
   :id: test_out_of_domain_formula_rejected
   :verifies: SETA-R08
   :passed: set-a

.. test::
   :id: test_public_metrics_reproducible
   :verifies: SETA-R09
   :passed: set-a

.. test::
   :id: test_public_metrics_missing_exposure_unknown
   :verifies: SETA-R09
   :passed: set-a

.. test::
   :id: test_public_metrics_reject_unimplemented_correction
   :verifies: SETA-R09
   :passed: set-a
