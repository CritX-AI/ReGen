-- Twenty tables with the declared types of an ordinary application, loaded into SQLite and
-- dumped with the shell's .dump before conversion. Each declared type has SQLite's own
-- affinity; the values are what that affinity stores. DATE, DATETIME and JSON columns that
-- hold only text keep it; inline defaults and checks are omitted, counted and refused with
-- --strict, their rows and keys carried.
PRAGMA foreign_keys = ON;
CREATE TABLE users (id INTEGER PRIMARY KEY, email VARCHAR(255) NOT NULL UNIQUE, name NVARCHAR(100), is_admin BOOLEAN NOT NULL, created_at DATETIME NOT NULL, karma BIGINT, avatar BLOB);
INSERT INTO users VALUES (1, 'ann@example.org', 'Ann O''Neil', 1, 1700000000, 9007199254740993, X'89504e47'), (2, 'bob@example.org', NULL, 0, 1700003600, -9223372036854775808, NULL), (3, 'zoë@example.org', 'Zoë 🐇', 0, 0, 9223372036854775807, X'');
CREATE TABLE categories (id INTEGER PRIMARY KEY, name CHARACTER(40) NOT NULL, parent_id INTEGER REFERENCES categories(id));
INSERT INTO categories VALUES (1, 'Books', NULL), (2, 'Science fiction', 1);
CREATE TABLE products (id INTEGER PRIMARY KEY, sku VARCHAR(32) NOT NULL UNIQUE, title TEXT NOT NULL, price DECIMAL(10,2) NOT NULL, weight FLOAT, rating DOUBLE PRECISION, category_id INTEGER REFERENCES categories(id));
INSERT INTO products VALUES (1, 'BK-001', 'Dune', 9.99, 0.35, 4.75, 2), (2, 'BK-002', 'The "Quoted" Title; DROP TABLE x;', 0, NULL, NULL, 1), (3, 'KT-1', 'Line one' || char(10) || 'line two', 129, 1.5, 0.1, NULL);
CREATE TABLE tags (id TINYINT PRIMARY KEY NOT NULL, label VARCHAR(40) NOT NULL);
INSERT INTO tags VALUES (1, 'new'), (2, 'sale');
CREATE TABLE product_tags (product_id INTEGER NOT NULL REFERENCES products(id), tag_id TINYINT NOT NULL REFERENCES tags(id), PRIMARY KEY (product_id, tag_id));
INSERT INTO product_tags VALUES (1, 1), (1, 2), (3, 2);
CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES users(id), placed_at DATETIME NOT NULL, status VARCHAR(16) NOT NULL, note TEXT, total NUMERIC);
INSERT INTO orders VALUES (1, 1, 1714557600, 'paid', NULL, 19.98), (2, 3, 1714649400, 'open', 'leave at the door', NULL);
CREATE TABLE order_items (order_id INTEGER NOT NULL REFERENCES orders(id), line SMALLINT NOT NULL, product_id INTEGER NOT NULL REFERENCES products(id), quantity INT NOT NULL, unit_price NUMERIC(10,2) NOT NULL, PRIMARY KEY (order_id, line));
INSERT INTO order_items VALUES (1, 1, 1, 2, 9.99), (2, 1, 3, 1, 129), (2, 2, 2, 3, 0);
CREATE TABLE invoices (id INTEGER PRIMARY KEY, order_id INTEGER UNIQUE REFERENCES orders(id), issued_on INT8 NOT NULL, amount REAL NOT NULL, pdf BLOB);
INSERT INTO invoices VALUES (1, 1, 20240501, 19.98, X'255044462d312e370a'), (2, NULL, 20240601, 0.0, NULL);
CREATE TABLE payments (id INTEGER PRIMARY KEY, invoice_id INTEGER REFERENCES invoices(id), paid_at DATETIME, amount DECIMAL(12,2) NOT NULL, method VARCHAR(20), reference TEXT);
INSERT INTO payments VALUES (1, 1, 1714637700, 19.98, 'card', 'a1b2c3d4-e5f6-4789-8abc-def012345678'), (2, NULL, NULL, -5, NULL, NULL);
CREATE TABLE addresses (id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id), line1 VARCHAR(120) NOT NULL, line2 VARCHAR(120), city NATIVE CHARACTER(80) NOT NULL, postal_code VARYING CHARACTER(12), country NCHAR(2) NOT NULL);
INSERT INTO addresses VALUES (1, 1, '1 Main St', NULL, 'Springfield', '12345', 'US'), (2, 3, 'Straße 5', 'Hinterhaus', 'Köln', NULL, 'DE');
CREATE TABLE sessions (token TEXT PRIMARY KEY NOT NULL, user_id INTEGER NOT NULL REFERENCES users(id), started_at DATETIME NOT NULL, expires DATE, data JSON);
INSERT INTO sessions VALUES ('00000000-0000-4000-8000-000000000000', 1, '2024-05-01 12:00:00', '2024-05-02', '{"theme":"dark"}'), ('11111111-1111-4111-8111-111111111111', 2, '1970-01-01T00:00:00Z', NULL, '[1, 2.50, null]');
CREATE TABLE audit_log (id INTEGER PRIMARY KEY, at DATETIME NOT NULL, actor VARCHAR(255), action TEXT NOT NULL, payload JSON);
INSERT INTO audit_log VALUES (1, 1714521600, 'ann@example.org', 'login', '{"ip":"192.0.2.1"}'), (2, 1714521601, NULL, 'cron', NULL);
CREATE TABLE settings (key VARCHAR(64) PRIMARY KEY NOT NULL, value TEXT, enabled BOOLEAN DEFAULT 1, updated_at DATETIME, CHECK (length(key) > 0));
INSERT INTO settings VALUES ('site.name', 'Example', 1, 1704067200), ('mail.from', NULL, 0, NULL), ('empty', '', NULL, NULL);
CREATE TABLE reviews (id INTEGER PRIMARY KEY, product_id INTEGER NOT NULL REFERENCES products(id), user_id INTEGER REFERENCES users(id), stars MEDIUMINT NOT NULL, body TEXT, helpful_ratio REAL);
INSERT INTO reviews VALUES (1, 1, 1, 5, 'A classic.', 0.875), (2, 3, NULL, 2, NULL, NULL);
CREATE TABLE inventory (product_id INTEGER PRIMARY KEY REFERENCES products(id), on_hand INTEGER NOT NULL, reserved UNSIGNED BIG INT NOT NULL, reorder_level INT2);
INSERT INTO inventory VALUES (1, 120, 4, 10), (2, 0, 0, NULL), (3, 2147483647, 4294967296, 32767);
CREATE TABLE shipments (id INTEGER PRIMARY KEY, order_id INTEGER NOT NULL REFERENCES orders(id), carrier VARCHAR(40), shipped_at DATETIME, weight DOUBLE);
INSERT INTO shipments VALUES (1, 1, 'DHL', 1714640400, 0.7), (2, 2, NULL, NULL, NULL);
CREATE TABLE coupons (code VARCHAR(20) PRIMARY KEY NOT NULL, percent_off NUMERIC, valid_from DATE NOT NULL, max_uses INTEGER, active BOOLEAN NOT NULL);
INSERT INTO coupons VALUES ('SPRING10', 12.5, 20240301, 100, 1), ('FLAT5', NULL, 20240101, NULL, 0);
CREATE TABLE events (id INTEGER PRIMARY KEY, kind VARCHAR(32) NOT NULL, occurred_at DATETIME NOT NULL, properties TEXT NOT NULL, extra);
INSERT INTO events VALUES (1, 'page_view', 1714557600, '{"path":"/"}', X'00'), (2, 'purchase', 1714557900, '{"order":1}', NULL);
CREATE TABLE measurements (id INTEGER PRIMARY KEY, sensor VARCHAR(16) NOT NULL, reading REAL NOT NULL, quality NUMERIC, raw BLOB);
INSERT INTO measurements VALUES (1, 'temp-1', 21.5, 0.95, X'00ff10'), (2, 'temp-1', -273.15, 1, NULL), (3, 'pressure', 1e300, 2.5e-7, X''), (4, 'pressure', 5e-324, -12345678901234567, NULL), (5, 'overflow', 1e999, -1e999, NULL), (6, 'overflow', -1e999, 1e999, NULL);
CREATE TABLE strict_notes (id INTEGER PRIMARY KEY, title TEXT NOT NULL, words INT, score REAL, body ANY) STRICT;
INSERT INTO strict_notes VALUES (1, 'first', 2, 1.25, X'0102'), (2, 'second', NULL, NULL, NULL);
