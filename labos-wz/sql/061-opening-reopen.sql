-- Reopening is an explicit, audited service operation; retain a database guard against accidental reopening.
BEGIN;
CREATE OR REPLACE FUNCTION lab_opening_no_reopen() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
 IF OLD.closed AND NOT NEW.closed AND current_setting('labos.opening_reopen',true) IS DISTINCT FROM 'on' THEN
  RAISE EXCEPTION '期初只能通过授权的重开操作开启' USING ERRCODE='23514';
 END IF; RETURN NEW; END $$;
COMMIT;
