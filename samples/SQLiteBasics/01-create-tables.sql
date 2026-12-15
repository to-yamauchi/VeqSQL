CREATE TABLE IF NOT EXISTS sample_customers (
    customer_id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    city TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sample_orders (
    order_id INTEGER PRIMARY KEY,
    customer_id INTEGER NOT NULL REFERENCES sample_customers (customer_id),
    ordered_on TEXT NOT NULL,
    amount_yen INTEGER NOT NULL CHECK (amount_yen >= 0)
);
