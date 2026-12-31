.. _PG-SRS:

PostgreSQL integration
======================

.. req:: PostgreSQL transport
   :id: REQ-01
   :cert_check: binding_field_equals
   :cert_path: deployment.txt
   :cert_pointer: /transport
   :cert_expected: verify-full

   The collector shall verify the PostgreSQL server certificate and host name.

.. req:: Database network
   :id: REQ-02
   :cert_check: binding_field_equals
   :cert_path: deployment.txt
   :cert_pointer: /database
   :cert_expected: internal

   PostgreSQL shall listen on port 5432 without publishing a host port.

.. req:: Image identity
   :id: REQ-03
   :cert_check: binding_field_equals
   :cert_path: deployment.txt
   :cert_pointer: /images
   :cert_expected: sha256

   Each container image shall specify a SHA-256 digest.

.. req:: Process isolation
   :id: REQ-04
   :cert_check: binding_field_equals
   :cert_path: deployment.txt
   :cert_pointer: /execution
   :cert_expected: nonroot-readonly

   Each container shall run under a nonzero UID with a read-only root filesystem.

.. req:: Schema migration
   :id: REQ-05
   :cert_check: binding_field_equals
   :cert_path: deployment.txt
   :cert_pointer: /migration
   :cert_expected: verified

   The deployment shall bind the PostgreSQL schema digest and preserve keys and seed values through migration.

.. req:: Audit retention
   :id: REQ-06
   :cert_check: binding_field_equals
   :cert_path: deployment.txt
   :cert_pointer: /audit_days
   :cert_expected: 90

   The collector shall retain its audit records for 90 days.
