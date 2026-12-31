INSERT INTO meta(key, value) VALUES ('hub.state', 'moved'), ('hub.moved_to', 'https://sync.example');
CREATE TRIGGER hub_log_closed BEFORE INSERT ON hub_log
             BEGIN SELECT RAISE(ABORT, 'this library moved to an account'); END;
