BEGIN;
ALTER TABLE lab_stock_adjustment ADD COLUMN remainder_unit text,
 ADD COLUMN package_capacity numeric(16,3), ADD COLUMN measured_remainder numeric(16,3),
 ADD CHECK ((remainder_unit IS NULL AND package_capacity IS NULL AND measured_remainder IS NULL) OR
 (remainder_unit IS NOT NULL AND remainder_unit IN ('mL','g') AND package_capacity IS NOT NULL AND measured_remainder IS NOT NULL
 AND bottle_opened_on IS NOT NULL AND measured_remainder>0 AND package_capacity>=measured_remainder
 AND qty_m=round(1000*measured_remainder/package_capacity) AND (qty_m<1000 OR measured_remainder=package_capacity)));
COMMIT;
