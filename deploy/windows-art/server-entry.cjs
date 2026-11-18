'use strict';

// A closed supervisor pipe stops only this installation's backend.
process.stdin.resume();
process.stdin.on('end', () => process.exit(0));
require('./application/src/server.js');
