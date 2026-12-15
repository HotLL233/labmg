BEGIN;
ALTER TABLE lab_request DROP CONSTRAINT lab_request_department_requires_shared;
DROP INDEX lab_request_collaborative_department;
CREATE INDEX lab_request_collaborative_department ON lab_request(collaborative_department_id,id) WHERE collaborative_department_id IS NOT NULL;
COMMIT;
