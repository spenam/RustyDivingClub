-- 0001_init.sql
-- Consolidated initial schema (supersedes old 0001..0004).
-- Target: BRAND-NEW database. Do not apply on top of an existing DB.

CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- ---------------------------------------------------------------------------
-- Members
-- ---------------------------------------------------------------------------
CREATE TABLE members (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    full_name    TEXT NOT NULL,
    active       BOOLEAN NOT NULL DEFAULT TRUE,
    diving_level TEXT,
    apnea_level  TEXT,
    material     BOOLEAN NOT NULL DEFAULT FALSE,
    tiv_qualified BOOLEAN NOT NULL DEFAULT FALSE,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT members_diving_level_check
        CHECK (diving_level IS NULL OR diving_level IN (
            'N1','PN1','N2','PN2','N3','PN3',
            'N4','PN4','E1','E2','E3','E4'
        )),
    CONSTRAINT members_apnea_level_check
        CHECK (apnea_level IS NULL OR apnea_level IN (
            'Débutant',
            'Apnéiste (Indoor Freediver 1*)',
            'Apnéiste en eau libre (Outdoor Freediver 1*)',
            'Apnéiste confirmé (Indoor Freediver 2*)',
            'MEF1','MEF2','IE2'
        ))
);

CREATE INDEX members_diving_level_idx ON members(diving_level);
CREATE INDEX members_full_name_idx ON members(full_name);

-- ---------------------------------------------------------------------------
-- Equipment categories & equipment
-- ---------------------------------------------------------------------------
CREATE TABLE equipment_categories (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name        TEXT NOT NULL UNIQUE,
    description TEXT
);

CREATE TABLE equipment (
    id                    UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    qr_uuid               UUID NOT NULL UNIQUE DEFAULT gen_random_uuid(),
    category_id           UUID REFERENCES equipment_categories(id),
    name                  TEXT NOT NULL,
    brand                 TEXT,
    regulator_connection  TEXT
        CONSTRAINT equipment_regulator_connection_check
        CHECK (regulator_connection IS NULL OR regulator_connection IN ('DIN', 'ETRIER')),
    size                  TEXT,
    description           TEXT,
    serial_number         TEXT UNIQUE,
    attributes            JSONB NOT NULL DEFAULT '{}'::jsonb,
    responsible_member_id UUID REFERENCES members(id) ON DELETE SET NULL,
    characteristic_date   DATE,
    status                TEXT NOT NULL DEFAULT 'available'
        CONSTRAINT equipment_status_check
        CHECK (status IN ('available', 'checked_out', 'in_revision')),
    condition_status      TEXT NOT NULL DEFAULT 'ready'
        CONSTRAINT equipment_condition_status_check
        CHECK (condition_status IN ('ready', 'needs_repair')),
    created_at            TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at            TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX equipment_status_idx ON equipment(status);
CREATE INDEX equipment_category_idx ON equipment(category_id);
CREATE INDEX equipment_responsible_member_idx
    ON equipment(responsible_member_id) WHERE responsible_member_id IS NOT NULL;
CREATE INDEX equipment_name_idx ON equipment(name);

-- Keep updated_at accurate (the old schema had the column but nothing maintained it).
CREATE OR REPLACE FUNCTION set_updated_at() RETURNS trigger AS $$
BEGIN
    NEW.updated_at := now();
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER equipment_set_updated_at
    BEFORE UPDATE ON equipment
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- TIV inspections and later status changes share a date, outcome and comments.
-- Family-specific measurements live in one-to-one tables.
CREATE TABLE equipment_tiv_inspections (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    equipment_id UUID NOT NULL REFERENCES equipment(id) ON DELETE CASCADE,
    inspection_date DATE NOT NULL,
    comments TEXT,
    status_after_tiv TEXT NOT NULL
        CHECK (status_after_tiv IN ('OK', 'NOK', 'À réviser')),
    entry_type TEXT NOT NULL DEFAULT 'inspection'
        CHECK (entry_type IN ('inspection', 'status_change')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE equipment_tiv_regulator_details (
    inspection_id UUID PRIMARY KEY
        REFERENCES equipment_tiv_inspections(id) ON DELETE CASCADE,
    val_mp_bar DOUBLE PRECISION,
    gauge_pressure_indication DOUBLE PRECISION,
    second_stage_hose_first_stage TEXT,
    second_stage_hose_second_stage TEXT,
    ds_hose_first_stage TEXT,
    ds_hose_ds TEXT,
    octopus_hose_first_stage TEXT,
    octopus_hose_octopus TEXT,
    gauge_hose_first_stage TEXT,
    gauge_hose_gauge TEXT
);

CREATE TABLE equipment_tiv_cylinder_details (
    inspection_id UUID PRIMARY KEY
        REFERENCES equipment_tiv_inspections(id) ON DELETE CASCADE,
    ffessm_database_ok BOOLEAN,
    tiv_technician TEXT,
    post_tiv_status TEXT
        CHECK (post_tiv_status IS NULL OR post_tiv_status IN ('OK', 'À requalifier')),
    external_repairs TEXT,
    internal_repairs TEXT
);

CREATE TABLE equipment_tiv_stab_details (
    inspection_id UUID PRIMARY KEY
        REFERENCES equipment_tiv_inspections(id) ON DELETE CASCADE,
    octo_hook BOOLEAN,
    functional_dumps BOOLEAN,
    fen_stop_functional BOOLEAN,
    marking_ok BOOLEAN,
    general_condition TEXT
        CHECK (general_condition IS NULL OR general_condition IN ('Usée', 'Moyenne', 'Bonne', 'Neuve')),
    holds_pressure_30min BOOLEAN
);

CREATE INDEX equipment_tiv_inspections_latest_idx
    ON equipment_tiv_inspections(equipment_id, inspection_date DESC, created_at DESC, id DESC);

CREATE TRIGGER equipment_tiv_inspections_set_updated_at
    BEFORE UPDATE ON equipment_tiv_inspections
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE VIEW latest_equipment_tiv AS
SELECT DISTINCT ON (equipment_id)
    i.id, i.equipment_id, i.inspection_date, i.status_after_tiv, c.post_tiv_status
FROM equipment_tiv_inspections i
LEFT JOIN equipment_tiv_cylinder_details c ON c.inspection_id=i.id
ORDER BY i.equipment_id, i.inspection_date DESC, i.created_at DESC, i.id DESC;

-- ---------------------------------------------------------------------------
-- Loans
-- ---------------------------------------------------------------------------
CREATE TABLE loans (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    equipment_id   UUID NOT NULL REFERENCES equipment(id),
    member_id      UUID NOT NULL REFERENCES members(id),
    loan_group_id  UUID NOT NULL DEFAULT gen_random_uuid(),
    checked_out_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    due_at         DATE,
    returned_at    TIMESTAMPTZ,
    notes          TEXT
);

CREATE UNIQUE INDEX one_open_loan_per_equipment
    ON loans(equipment_id) WHERE returned_at IS NULL;
CREATE INDEX loans_member_idx   ON loans(member_id);
CREATE INDEX loans_group_idx    ON loans(loan_group_id);
CREATE INDEX loans_due_open_idx ON loans(due_at) WHERE returned_at IS NULL;

-- ---------------------------------------------------------------------------
-- Equipment events (audit trail)
-- ---------------------------------------------------------------------------
CREATE TABLE equipment_events (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    equipment_id UUID NOT NULL REFERENCES equipment(id),
    loan_id      UUID REFERENCES loans(id),
    event_type   TEXT NOT NULL CHECK (event_type IN (
        'registered','checked_out','returned',
        'condition_changed','status_changed','maintenance_reported','maintenance_completed',
        'revision_started','revision_completed','condition_marked_ready','note'
    )),
    from_state   JSONB,
    to_state     JSONB,
    comment      TEXT NOT NULL CHECK (length(trim(comment)) > 0),
    occurred_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX equipment_events_item_time_idx
    ON equipment_events(equipment_id, occurred_at DESC);


-- Configurable category-specific characteristics (the definition is editable by club admins).
CREATE TABLE category_attribute_definitions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    category_id UUID NOT NULL REFERENCES equipment_categories(id) ON DELETE CASCADE,
    field_key TEXT NOT NULL,
    label TEXT NOT NULL,
    field_type TEXT NOT NULL DEFAULT 'text' CHECK (field_type IN ('text','number','date','boolean','select','textarea')),
    options JSONB NOT NULL DEFAULT '[]'::jsonb,
    required BOOLEAN NOT NULL DEFAULT FALSE,
    position INTEGER NOT NULL DEFAULT 0,
    UNIQUE(category_id, field_key)
);
CREATE INDEX category_attribute_definitions_order_idx ON category_attribute_definitions(category_id, position);


-- Common equipment families and editable default characteristic sets.
INSERT INTO equipment_categories(name, description) VALUES
 ('Bouteille','Scuba cylinders and TIV follow-up'),
 ('Détendeur','Regulators and associated instruments'),
 ('Stab','Buoyancy compensators')
ON CONFLICT(name) DO NOTHING;

INSERT INTO category_attribute_definitions(category_id,field_key,label,field_type,options,required,position)
SELECT c.id,v.key,v.label,v.kind,v.options::jsonb,v.required,v.pos
FROM equipment_categories c
CROSS JOIN (VALUES
 ('Bouteille','owner','Propriétaire','select','["Club","Membre"]',false,1),
 ('Bouteille','permanently_at_club','Toujours au club','boolean','[]',false,2),
 ('Bouteille','licence_number','Numéro de licence','text','[]',false,3),
 ('Bouteille','manufacturer','Fabricant','text','[]',false,4),
 ('Bouteille','brand','Marque','text','[]',false,5),
 ('Bouteille','block_serial','Numéro de série du bloc','text','[]',false,6),
 ('Bouteille','service_pressure_bar','Pression de service (bar)','number','[]',false,7),
 ('Bouteille','test_pressure_bar','Pression d’épreuve (bar)','number','[]',false,8),
 ('Bouteille','capacity_l','Volume (L)','number','[]',false,9),
 ('Bouteille','block_type','Type de bloc','select','["Aluminium","Acier"]',false,10),
 ('Bouteille','gas','Gaz','select','["Air","Nitrox","Oxygène pur"]',false,11),
 ('Bouteille','nitrox_percent','Pourcentage Nitrox (%)','number','[]',false,12),
 ('Bouteille','valve_brand','Marque robinetterie','text','[]',false,13),
 ('Bouteille','valve_type','Type robinetterie','select','["Mono sortie","Double sortie"]',false,14),
 ('Bouteille','valve_serial','Numéro de série robinetterie','text','[]',false,15),
 ('Bouteille','first_test_date','Date première épreuve','date','[]',false,16),
 ('Bouteille','last_test_date','Date dernière épreuve','date','[]',false,17),
 ('Bouteille','cylinder_color','Couleur','select','["Gris","Noir","Jaune","Blanc","Autre"]',false,18),
 ('Bouteille','other_color','Préciser autre couleur','text','[]',false,19),
 ('Bouteille','manufacture_date','Date de fabrication','date','[]',false,20),
 ('Bouteille','reformed','Réformée','boolean','[]',false,21),
 ('Bouteille','stolen','Volée','boolean','[]',false,22),
 ('Bouteille','pool_test','Test piscine','boolean','[]',false,31),
 ('Bouteille','pool_test_date','Date test piscine','date','[]',false,32),
 ('Détendeur','club_number','Numéro club','text','[]',false,1),
 ('Détendeur','manufacturer','Fabricant','text','[]',false,2),
 ('Détendeur','connection','Connexion','select','["DIN","INT"]',false,3),
 ('Détendeur','pressure_bar','P (bar)','number','[]',false,4),
 ('Détendeur','model','Modèle','text','[]',false,5),
 ('Détendeur','octopus_brand','Marque octopus','text','[]',false,6),
 ('Détendeur','gauge_brand','Marque manomètre','text','[]',false,7),
 ('Détendeur','serial_number','Numéro de série','text','[]',false,8),
 ('Détendeur','purchase_date','Date d’achat','date','[]',false,9),
 ('Détendeur','external_revision_date','Date révision externe','date','[]',false,10),
 ('Détendeur','open_water_safe','Sécurisé pour plongée eau libre','boolean','[]',false,11),
 ('Détendeur','comments','Commentaires','textarea','[]',false,12),
 ('Stab','club_number','Numéro club','text','[]',false,1),
 ('Stab','manufacturer','Fabricant','text','[]',false,2),
 ('Stab','review_date','Date de révision','date','[]',false,3),
 ('Stab','open_water_safe','Sécurisée pour plongée eau libre','boolean','[]',false,10),
 ('Stab','comments','Commentaires','textarea','[]',false,11)
) AS v(category_name,key,label,kind,options,required,pos)
WHERE c.name=v.category_name
ON CONFLICT(category_id,field_key) DO NOTHING;
