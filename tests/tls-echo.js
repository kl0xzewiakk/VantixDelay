// A TLS server that sends everything back. node tls-echo.js <port> <pfx>
'use strict';
require('tls').createServer({ pfx: require('fs').readFileSync(process.argv[3]), passphrase: 'x' }, s => { s.on('error', () => {}); s.pipe(s); }).on('tlsClientError', () => {}).listen(+process.argv[2], '127.0.0.1');
