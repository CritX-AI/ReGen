Computed
========

.. req:: Dynamic [[copy("title")]]
   :id: DYN-R01
   :status: [[copy("status", "DYN-R02")]]
   :priority: [[calc_sum("priority")]]
   :tags: a; [[tags()]]
   :verifies: [[links_from_content()]]
   :template: spec_template
   :jinja_content: true

   The value is :ndf:`copy("id")`.

.. needextend:: DYN-R01
   :status: approved

.. needimport:: needs.json

.. req::
   :id: DYN-R02
   :title_from_content:
   :delete: yes

   First sentence. Second sentence.

.. needtable::
   :filter: status == "approved"
