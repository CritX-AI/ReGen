.. _BRK-SRS:

==================
Brake requirements
==================

This document states the requirements of the *brake controller*
and their verification.

.. req:: Brake engagement
   :id: BRK-R01
   :status: approved
   :priority: 1
   :effort: 2.5
   :due: 2027-03-01
   :safety: yes
   :platforms: bench; vehicle
   :scope: host-tested; target qualification open

   The controller shall engage the brake within **150 ms**
   of a brake command.

   * on the bench
   * in the vehicle

.. req::
   :id: BRK-R02
   :STATUS: draft

   The controller shall report the brake state once per cycle, see ``state()``.

   .. spec:: State frame
      :id: BRK-S01
      :refines: BRK-R02

      The state is sent in frame ``0x21``::

         byte 0: state
         byte 1: counter

Verification
------------

.. test::
   :id: test_brake_engages_within_150_ms
   :verifies: BRK-R01, BRK-R02[status == "approved"]

.. needtable::
   :filter: type == "req"
   :columns: id, title, status
