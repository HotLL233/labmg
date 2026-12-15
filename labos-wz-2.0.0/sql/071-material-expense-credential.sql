BEGIN;

CREATE TABLE lab_material_expense_credential (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    sha256 text CHECK (sha256 ~ '^[0-9a-f]{64}$')
);

COMMIT;
