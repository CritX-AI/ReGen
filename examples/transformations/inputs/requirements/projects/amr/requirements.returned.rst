.. _AMR-SRS:

Software requirements
=====================

.. req::
   :id: AMR-R01
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Motion shall be inhibited on boot until manually acknowledged at standstill.

.. req::
   :id: AMR-R02
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Requested and measured speeds shall be within 0 to 1000 mm/s; payload shall be within 0 to 150 kg.

.. req::
   :id: AMR-R03
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Motion shall require conservative clearance for the greater of measured and requested speeds.

.. req::
   :id: AMR-R04
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Scanner age above 100 ms or cycle completion above 20 ms shall inhibit motion.

.. req::
   :id: AMR-R05
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Any protective or invalid-input condition shall latch a stop until manual safe reset.

.. req::
   :id: AMR-R06
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Missing release approval, incompatible configuration or overdue maintenance shall inhibit motion and reset.

.. req::
   :id: AMR-R07
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Retirement shall prevent motion and reset for the lifetime of the gate instance.

.. req::
   :id: AMR-R08
   :scope: host-reference-model
   :status: implemented; target evidence pending

   The clearance function shall reject all input outside its declared domain.

.. req::
   :id: AMR-R09
   :scope: host-reference-model
   :status: implemented; target evidence pending

   Published illustrative process metrics shall be reproducible from the supplied synthetic event ledger.

.. _AMR-EVD:

Recorded runs
=============

.. run::
   :id: amr
   :domain: industrial_robot
   :started_utc: 2026-11-06T19:32:20.003520+00:00
   :completed_utc: 2026-11-06T19:32:20.134265+00:00
   :exit_code: 0
   :status: passed

.. _AMR-VER:

Verification cases
==================

.. test::
   :id: test_boot_inhibits_motion
   :verifies: AMR-R01
   :passed: amr

.. test::
   :id: test_manual_reset_at_standstill
   :verifies: AMR-R01
   :passed: amr

.. test::
   :id: test_speed_and_payload_boundary
   :verifies: AMR-R02
   :passed: amr

.. test::
   :id: test_calculated_distance
   :verifies: AMR-R03
   :passed: amr

.. test::
   :id: test_distance_boundary
   :verifies: AMR-R03
   :passed: amr

.. test::
   :id: test_actual_speed_dominates_command
   :verifies: AMR-R03
   :passed: amr

.. test::
   :id: test_monotonic_clearance
   :verifies: AMR-R03
   :passed: amr

.. test::
   :id: test_stale_scanner_boundary
   :verifies: AMR-R04
   :passed: amr

.. test::
   :id: test_deadline_miss
   :verifies: AMR-R04
   :passed: amr

.. test::
   :id: test_no_automatic_restart
   :verifies: AMR-R05
   :passed: amr

.. test::
   :id: test_malformed_fail_closed
   :verifies: AMR-R05
   :passed: amr

.. test::
   :id: test_environment_interlocks
   :verifies: AMR-R05
   :passed: amr

.. test::
   :id: test_release_compatibility_and_maintenance
   :verifies: AMR-R06
   :passed: amr

.. test::
   :id: test_retirement_irreversible
   :verifies: AMR-R07
   :passed: amr

.. test::
   :id: test_out_of_domain_formula_rejected
   :verifies: AMR-R08
   :passed: amr

.. test::
   :id: test_public_metrics_reproducible
   :verifies: AMR-R09
   :passed: amr

.. test::
   :id: test_public_metrics_missing_exposure_unknown
   :verifies: AMR-R09
   :passed: amr

.. test::
   :id: test_public_metrics_reject_unimplemented_correction
   :verifies: AMR-R09
   :passed: amr
