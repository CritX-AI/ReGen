CREATE TABLE station (
    id INTEGER NOT NULL,
    name TEXT NOT NULL,
    PRIMARY KEY (id)
);
CREATE TABLE reading (
    station_id INTEGER NOT NULL,
    sample_time TEXT NOT NULL,
    temperature REAL NOT NULL,
    PRIMARY KEY (station_id, sample_time),
    FOREIGN KEY (station_id) REFERENCES station(id)
);
INSERT INTO station VALUES (1, 'North pier');
INSERT INTO station VALUES (2, 'West lock');
INSERT INTO reading VALUES (1, '2026-04-14T08:00:00Z', 11.25);
INSERT INTO reading VALUES (2, '2026-04-14T08:00:00Z', 12.5);
