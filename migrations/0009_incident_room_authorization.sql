BEGIN;
-- Operational changes require a decision by an authorized incident triager.
ALTER TABLE public.facility_incidents
    ADD COLUMN room_impact_confirmed boolean NOT NULL DEFAULT FALSE;
-- Retain the independent status until confirmed incidents stop affecting the room.
ALTER TABLE public.rooms
    ADD COLUMN incident_base_status public.room_status;
COMMIT;
