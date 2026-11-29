Preamble with a `phrase <https://example.org/a>`_ and H\ :sub:`2`\ O.

.. a comment
   on two lines

Structure
=========

Inline: ``literal *text*``, |name|, [1]_, reference_, anonymous__, :ref:`a role <target>`, `default role`, _`inline target` and escaped \*stars\*.

3. three

4. four

   continued

term : classifier
   Definition paragraph.

:field: body

:other:

Quoted:

   Block quote.

   -- Attribution

----

Literal:

::

   a
     b

::

   > quoted
   > literal

.. note::
   :class: wide

   Inside a note.

.. code-block:: python
   :linenos:

   print("x")

.. image:: picture.png

.. mermaid::

   graph TD

.. unknown-directive:: argument
   :option: value

   content

Deeper
------

.. [1] A footnote.

.. [CIT] A citation.

.. |name| replace:: text

.. _target: https://example.org/b

+---+---+
| a | b |
+---+---+

=====  =====
A      B
=====  =====

| line one
| line two

-a  option a
--long  option long

>>> 1 + 1
2
