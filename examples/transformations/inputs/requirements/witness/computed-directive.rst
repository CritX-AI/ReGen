.. _LOCK-SRS:

Lock requirements
=================

.. req::
   :id: LOCK-R01
   :status: approved
   :scope: host-tested; target qualification open

   The controller shall engage the lock within 200 ms of a lock command.

.. req:: Lock state report
   :id: LOCK-R02
   :status: draft
   :priority: 2

   The controller shall report the lock state **once** per cycle.

.. needextend:: LOCK-R01
   :status: draft

.. _LOCK-VER:

Lock verification
=================

.. test::
   :id: test_lock_engages_within_200_ms
   :verifies: LOCK-R01; LOCK-R02
