package <'RICH-SRS'> 'Rich requirements' {
    requirement <'RICH-R01'> 'First' {
        doc /*
         * The unit shall start soon and report state().
         *
         * on the bench
         *
         * in the vehicle
         */
        attribute 'status' = "approved";
        attribute 'priority' = 3;
        attribute 'effort' = 2.5;
        attribute 'safety' = true;
        attribute 'due' = "2027-03-01T10:00:00Z";
    }
    package <'RICH-SUB'> 'Details' {
        requirement <'RICH-R02'> {
            doc /*
             * Second paragraph one.
             *
             * Second paragraph two.
             */
            attribute 'status' = "draft";
        }
    }
}
package <'RICH-VER'> 'Rich verification' {
    verification <'test_rich_start'> {
        objective {
            verify 'RICH-SRS'::'RICH-R01';
            verify 'RICH-SRS'::'Details'::'RICH-R02';
        }
    }
}
