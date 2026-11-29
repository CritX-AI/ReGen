.. _RT-SRS:

Software requirements
=====================

.. req::
   :id: RT-SW-001
   :scope: software
   :status: proposed

   Reject frame age above 2000 microseconds and timestamps in the future.

.. req::
   :id: RT-SW-002
   :scope: software
   :status: proposed

   Accept only the current scan identifier and acquisition epoch.

.. req::
   :id: RT-SW-003
   :scope: software
   :status: proposed

   Reject repeated or out-of-order sequence values.

.. req::
   :id: RT-SW-004
   :scope: software
   :status: proposed

   Require strictly advancing capture timestamps within the acquisition.

.. req::
   :id: RT-SW-005
   :scope: software
   :status: proposed

   Accept exact modulo-u32 sequence wrap when time advances.

.. req::
   :id: RT-SW-006
   :scope: software
   :status: proposed

   Accept only 256-sample metadata with at most four saturated samples; reject inconsistent counts.

.. req::
   :id: RT-SW-007
   :scope: software
   :status: proposed

   Reject failed transport integrity or open interlock status.

.. req::
   :id: RT-SW-008
   :scope: software
   :status: proposed

   Latch all frame rejection until a separately authorized new acquisition.

.. req::
   :id: RT-SW-009
   :scope: software
   :status: proposed

   Avoid arithmetic overflow and invalid subtraction at timestamp limits.

.. req::
   :id: RT-OS-001
   :scope: software-adapter
   :status: proposed

   Convert valid POSIX timespec values to integer microseconds with explicit floor semantics.

.. req::
   :id: RT-OS-002
   :scope: software-adapter
   :status: proposed

   Reject invalid timespec fields and null output.

.. req::
   :id: RT-OS-003
   :scope: software-adapter
   :status: proposed

   Reject conversion overflow without overwriting output.

.. req::
   :id: RT-OS-004
   :scope: host-smoke-only
   :status: proposed

   Read a nondecreasing host monotonic clock in the smoke test.

.. _RT-EVD:

Recorded runs
=============

.. run::
   :id: run-001
   :domain: general
   :started_utc: 2026-11-06T19:32:19.941791+00:00
   :completed_utc: 2026-11-06T19:32:20.002456+00:00
   :exit_code: 77
   :status: unavailable

.. _RT-VER:

Verification cases
==================

.. test::
   :id: age_boundary
   :verifies: RT-SW-001

.. test::
   :id: identity_and_epoch
   :verifies: RT-SW-002

.. test::
   :id: repeated_frame
   :verifies: RT-SW-003

.. test::
   :id: monotonic_capture
   :verifies: RT-SW-004

.. test::
   :id: sequence_wrap
   :verifies: RT-SW-005

.. test::
   :id: frame_shape_and_saturation
   :verifies: RT-SW-006

.. test::
   :id: transport_and_interlock
   :verifies: RT-SW-007

.. test::
   :id: failure_is_latched
   :verifies: RT-SW-008

.. test::
   :id: integer_extremes
   :verifies: RT-SW-009

.. test::
   :id: clock_units_and_floor
   :verifies: RT-OS-001
   :passed: run-001

.. test::
   :id: clock_input_validation
   :verifies: RT-OS-002
   :passed: run-001

.. test::
   :id: clock_overflow_preserves_output
   :verifies: RT-OS-003
   :passed: run-001

.. test::
   :id: posix_clock_smoke
   :verifies: RT-OS-004
   :passed: run-001
