-- Twenty tables with the declared types of an ordinary application, loaded into PostgreSQL
-- and dumped with pg_dump before conversion. Inline defaults and checks are omitted from the
-- written tables, counted, and refused with --strict; their rows and keys are carried.
CREATE TABLE categories (id serial PRIMARY KEY, name varchar(80) NOT NULL, parent_id integer REFERENCES categories(id));
INSERT INTO categories (name, parent_id) VALUES ('Books', NULL), ('Science fiction', 1), ('Café & Küche', NULL);

CREATE TABLE users (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, email varchar(255) NOT NULL UNIQUE, display_name text, is_admin boolean NOT NULL, created_at timestamptz NOT NULL, last_login timestamp, birthday date);
INSERT INTO users (email, display_name, is_admin, created_at, last_login, birthday) VALUES
 ('ann@example.org', 'Ann O''Neil', true, '2021-03-04 05:06:07.123456+00', '2024-02-29 23:59:59.5', '1980-02-29'),
 ('bob@example.org', NULL, false, '1999-12-31 23:00:00-02', NULL, NULL),
 ('zoë@example.org', 'Zoë 🐇', false, '2024-01-01 00:00:00+00', '2024-01-01 00:00:00', '0044-03-15 BC');

CREATE TABLE accounts (id uuid PRIMARY KEY, user_id bigint NOT NULL REFERENCES users(id) ON DELETE CASCADE, balance numeric(14,2) NOT NULL, overdraft numeric(14,2), currency varchar(3) NOT NULL);
INSERT INTO accounts VALUES ('0b9f4c2e-3d1a-4f5b-9c8e-7a6b5c4d3e2f', 1, 1234.50, NULL, 'EUR'), ('ffffffff-0000-4000-8000-000000000001', 2, -0.01, 500.00, 'USD');

CREATE TABLE products (id integer PRIMARY KEY, sku varchar(32) NOT NULL UNIQUE, title text NOT NULL, price numeric(10,2) NOT NULL CHECK (price >= 0), weight_kg real, rating double precision, category_id integer REFERENCES categories(id));
INSERT INTO products VALUES (1, 'BK-001', 'Dune', 9.99, 0.35, 4.75, 2), (2, 'BK-002', 'The "Quoted" Title; DROP TABLE x;', 0.00, NULL, NULL, 1), (3, 'KT-1', E'Line one\nline two\ttab', 129.00, 1.5, 0.1, 3);

CREATE TABLE tags (id smallint PRIMARY KEY, label varchar(40) NOT NULL);
INSERT INTO tags VALUES (1, 'new'), (2, 'sale'), (-32768, 'lowest'), (32767, 'highest');

CREATE TABLE product_tags (product_id integer NOT NULL REFERENCES products(id), tag_id smallint NOT NULL REFERENCES tags(id), PRIMARY KEY (product_id, tag_id));
INSERT INTO product_tags VALUES (1, 1), (1, 2), (3, 2);

CREATE TABLE orders (id bigserial PRIMARY KEY, user_id bigint REFERENCES users(id), placed_at timestamptz NOT NULL, status varchar(16) NOT NULL DEFAULT 'open', note text, total numeric(12,2));
INSERT INTO orders (user_id, placed_at, status, note, total) VALUES (1, '2024-05-01 10:00:00+00', 'paid', NULL, 19.98), (3, '2024-05-02 11:30:00.25+00', 'open', 'leave at the door', NULL);

CREATE TABLE order_items (order_id bigint NOT NULL REFERENCES orders(id), line integer NOT NULL, product_id integer NOT NULL REFERENCES products(id), quantity integer NOT NULL, unit_price numeric(10,2) NOT NULL, PRIMARY KEY (order_id, line));
INSERT INTO order_items VALUES (1, 1, 1, 2, 9.99), (2, 1, 3, 1, 129.00), (2, 2, 2, 3, 0.00);

CREATE TABLE invoices (id integer PRIMARY KEY, order_id bigint UNIQUE REFERENCES orders(id), issued_on date NOT NULL, due_on date, amount numeric NOT NULL, pdf bytea);
INSERT INTO invoices VALUES (1, 1, '2024-05-01', '2024-05-31', 19.980, '\x255044462d312e370a'), (2, NULL, '2024-06-01', NULL, 0, NULL);

CREATE TABLE payments (id bigint PRIMARY KEY, invoice_id integer REFERENCES invoices(id), paid_at timestamptz, amount numeric(12,2) NOT NULL, method varchar(20), reference uuid);
INSERT INTO payments VALUES (1, 1, '2024-05-02 08:15:00+00', 19.98, 'card', 'a1b2c3d4-e5f6-4789-8abc-def012345678'), (2, NULL, NULL, -5.00, NULL, NULL);

CREATE TABLE addresses (id integer PRIMARY KEY, user_id bigint NOT NULL REFERENCES users(id), line1 varchar(120) NOT NULL, line2 varchar(120), city varchar(80) NOT NULL, postal_code varchar(12), country character varying(2) NOT NULL);
INSERT INTO addresses VALUES (1, 1, '1 Main St', NULL, 'Springfield', '12345', 'US'), (2, 3, 'Straße 5', 'Hinterhaus', 'Köln', NULL, 'DE');

CREATE TABLE sessions (token uuid PRIMARY KEY, user_id bigint NOT NULL REFERENCES users(id), started_at timestamp NOT NULL, expires_at timestamp(0), data jsonb);
INSERT INTO sessions VALUES ('00000000-0000-4000-8000-000000000000', 1, '2024-05-01 12:00:00.000001', '2024-05-02 12:00:00', '{"theme": "dark", "cart": [1, 2.50, null], "nested": {"ok": true}}'), ('11111111-1111-4111-8111-111111111111', 2, '1970-01-01 00:00:00', NULL, NULL);

CREATE TABLE audit_log (id bigint PRIMARY KEY, at timestamptz NOT NULL, actor varchar(255), action text NOT NULL, payload json);
INSERT INTO audit_log VALUES (1, '2024-05-01 00:00:00+00', 'ann@example.org', 'login', '{"ip": "192.0.2.1", "ip": "duplicate keys kept"}'), (2, '2024-05-01 00:00:01+00', NULL, 'cron', '[ 1 , 2.0 , "x" ]'), (3, '2024-05-01 00:00:02+00', 'bob', 'noop', NULL);

CREATE TABLE settings (key varchar(64) PRIMARY KEY, value text, enabled boolean DEFAULT true, updated_at timestamp);
INSERT INTO settings VALUES ('site.name', 'Example', true, '2024-01-01 00:00:00'), ('mail.from', NULL, false, NULL), ('empty', '', NULL, NULL);

CREATE TABLE reviews (id integer PRIMARY KEY, product_id integer NOT NULL REFERENCES products(id), user_id bigint REFERENCES users(id), stars smallint NOT NULL, body text, helpful_ratio real, posted_on date NOT NULL);
INSERT INTO reviews VALUES (1, 1, 1, 5, 'A classic.', 0.875, '2024-04-01'), (2, 3, NULL, 2, NULL, NULL, '2024-04-02');

CREATE TABLE inventory (product_id integer PRIMARY KEY REFERENCES products(id), on_hand integer NOT NULL, reserved integer NOT NULL, reorder_level smallint, last_counted timestamptz);
INSERT INTO inventory VALUES (1, 120, 4, 10, '2024-05-01 06:00:00+00'), (2, 0, 0, NULL, NULL), (3, 2147483647, -2147483648, 32767, '2024-05-01 06:00:00.999999+00');

CREATE TABLE shipments (id integer PRIMARY KEY, order_id bigint NOT NULL REFERENCES orders(id), carrier varchar(40), tracking varchar(64), shipped_at timestamptz, delivered_on date, weight_kg double precision);
INSERT INTO shipments VALUES (1, 1, 'DHL', 'JD0146000000', '2024-05-02 09:00:00+00', '2024-05-04', 0.7), (2, 2, NULL, NULL, NULL, NULL, NULL);

CREATE TABLE coupons (code varchar(20) PRIMARY KEY, percent_off numeric(5,2), amount_off numeric(10,2), valid_from date NOT NULL, valid_until date, max_uses integer, active boolean NOT NULL, CONSTRAINT coupons_percent CHECK (percent_off <= 100));
INSERT INTO coupons VALUES ('SPRING10', 10.00, NULL, '2024-03-01', '2024-05-31', 100, true), ('FLAT5', NULL, 5.00, '2024-01-01', NULL, NULL, false);

CREATE TABLE events (id bigint PRIMARY KEY, kind varchar(32) NOT NULL, occurred_at timestamptz NOT NULL, properties jsonb NOT NULL, source_ip text);
INSERT INTO events VALUES (1, 'page_view', '2024-05-01 10:00:00+00', '{"path": "/", "ms": 12}', '192.0.2.10'), (2, 'purchase', '2024-05-01 10:05:00+00', '{"order": 1, "total": 19.98, "items": ["BK-001", "BK-001"]}', NULL);

CREATE TABLE measurements (id integer PRIMARY KEY, sensor varchar(16) NOT NULL, taken_at timestamp(3) NOT NULL, reading double precision NOT NULL, calibrated real, quality numeric, raw bytea);
INSERT INTO measurements VALUES (1, 'temp-1', '2024-05-01 00:00:00.123', 21.5, 21.25, 0.95, '\x00ff10'), (2, 'temp-1', '2024-05-01 00:01:00', -273.15, NULL, 'NaN', NULL), (3, 'pressure', '2024-05-01 00:02:00.5', 1e300, 3.4028235e38, 'Infinity', '\x'), (4, 'pressure', '2024-05-01 00:03:00', 5e-324, -1.0e-45, '-Infinity', NULL), (5, 'overflow', '2024-05-01 00:04:00', 'Infinity', '-Infinity', 1, NULL);
