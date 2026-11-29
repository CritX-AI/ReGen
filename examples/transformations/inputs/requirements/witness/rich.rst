.. _RICH-SRS:

Rich requirements
=================

Introductory text outside every need.

.. req:: First
   :id: RICH-R01
   :status: approved
   :priority: 3
   :effort: 2.5
   :safety: true
   :due: 2027-03-01T10:00:00Z
   :platforms: bench; vehicle

   The unit shall start *soon* and report ``state()``.

   - on the bench

   - in the vehicle

.. _RICH-SUB:

Details
-------

.. req::
   :id: RICH-R02
   :status: draft

   Second paragraph one.

   Second paragraph two.

.. _RICH-VER:

Rich verification
=================

.. test::
   :id: test_rich_start
   :verifies: RICH-R01; RICH-R02
