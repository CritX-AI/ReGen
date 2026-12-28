.. _SETB-SRS:

Software requirements
=====================

.. req::
   :id: SETB-SW-001
   :scope: host-component
   :status: implemented

   Accept healthy authenticated primary and fallback packets from the approved schema and boot epochs.

.. req::
   :id: SETB-SW-002
   :scope: host-component
   :status: implemented

   Accept age 30 ms and reject age 31 ms without advancing replay state.

.. req::
   :id: SETB-SW-003
   :scope: host-component
   :status: implemented

   Reject duplicate, backward and forward sequence jumps above 16 while accepting a forward jump of 16.

.. req::
   :id: SETB-SW-004
   :scope: host-component
   :status: implemented

   Reject failed authentication, unhealthy paths, unexpected schemas and unapproved epochs without initializing replay state.

.. req::
   :id: SETB-SW-005
   :scope: host-component
   :status: implemented

   Handle bounded modular time and sequence wrap and reject future capture time.

.. req::
   :id: SETB-SW-006
   :scope: host-component
   :status: implemented

   Latch fallback mode on a primary contract failure and latch emergency request on subsequent fallback failure.

.. req::
   :id: SETB-SW-007
   :scope: host-component
   :status: implemented

   Latch primary-channel fallback mode on fallback loss; request emergency only if the selected survivor, both paths or supervisor state are unavailable.

.. req::
   :id: SETB-SW-008
   :scope: host-component
   :status: implemented

   Reject unauthenticated fresh-sequence input without advancing primary replay state across 1024 independent histories.

.. _SETB-SUP:

Supplier contracts
==================

.. contract::
   :id: MCU-SM-01
   :supplier_manual: Synthetic MCU safety manual v3
   :assumption: External watchdog and bounded ECC handling; fallback independence cannot rely on identical shared clock and supply.
   :allocation: hardware power and clock; software watchdog task
   :owner: hardware safety integrator
   :verification: Schematic, FMEDA and injected stuck-CPU/ECC faults
   :status: open-target-evidence

.. contract::
   :id: HSM-SM-02
   :supplier_manual: Synthetic HSM safety/security manual v2
   :assumption: Authenticated boot epoch and verification within 3 ms under bounded queue load.
   :allocation: HSM; gateway admission control; middleware metadata
   :owner: cybersecurity integrator
   :verification: Target timing under traffic saturation and key/reset/replay tests
   :status: open-target-evidence

.. contract::
   :id: RTOS-SM-03
   :supplier_manual: Synthetic RTOS safety manual v4
   :assumption: Memory and time isolation includes interrupts DMA and shared bus interference.
   :allocation: OS partitions; MPU/IOMMU; task and interrupt budgets
   :owner: software platform integrator
   :verification: WCET and response-time analysis plus interference injection
   :status: open-target-evidence

.. contract::
   :id: POWER-SM-04
   :supplier_manual: Synthetic output interface manual v5
   :assumption: Command and power paths remain available for the validated fallback mode duration.
   :allocation: system power architecture; redundant output paths; fallback operating limits
   :owner: system owner
   :verification: Dependent failure analysis, brownout and shutdown trials under load
   :status: open-target-evidence

.. _SETB-EVD:

Recorded runs
=============

.. run::
   :id: set-b
   :domain: synthetic
   :started_utc: 2026-11-06T19:32:19.817809+00:00
   :completed_utc: 2026-11-06T19:32:19.940150+00:00
   :exit_code: 0
   :status: passed

.. _SETB-VER:

Verification cases
==================

.. test::
   :id: nominal
   :verifies: SETB-SW-001
   :passed: set-b

.. test::
   :id: freshness_boundary
   :verifies: SETB-SW-002
   :passed: set-b

.. test::
   :id: replay_and_sequence_window
   :verifies: SETB-SW-003
   :passed: set-b

.. test::
   :id: contract_rejection
   :verifies: SETB-SW-004
   :passed: set-b

.. test::
   :id: modular_counters
   :verifies: SETB-SW-005
   :passed: set-b

.. test::
   :id: failover_and_latch
   :verifies: SETB-SW-006
   :passed: set-b

.. test::
   :id: fallback_loss_with_good_primary
   :verifies: SETB-SW-007
   :passed: set-b

.. test::
   :id: repeated_fault_injection
   :verifies: SETB-SW-008
   :passed: set-b
