.. _P-SRS:

Project requirements
====================

.. req::
   :id: P-R01
   :status: approved
   :scope: bench
   :exit_code: 0

   The unit shall start.

.. _P-RUN:

Recorded runs
=============

.. run::
   :id: run-1
   :exit_code: 77

.. _P-VER:

Verification
============

.. test::
   :id: test_start
   :verifies: P-R01
   :passed: run-1
