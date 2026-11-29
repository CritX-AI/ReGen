.. req:: Brake engagement
   :id: BRK-R01
   :due: 2027-03-01
   :effort: 2.5
   :platforms: bench; vehicle
   :priority: 1
   :safety: true
   :scope: host-tested; target qualification open
   :status: approved

   The controller shall engage the brake within **150 ms** of a brake command.

   - on the bench

   - in the vehicle

.. req::
   :id: BRK-R02
   :status: draft

   The controller shall report the brake state once per cycle, see ``state()``.

.. spec:: State frame
   :id: BRK-S01
   :refines: BRK-R02

   The state is sent in frame ``0x21``:

   ::

      byte 0: state
      byte 1: counter

.. test::
   :id: test_brake_engages_within_150_ms
   :verifies: BRK-R01; BRK-R02[status == "approved"]
