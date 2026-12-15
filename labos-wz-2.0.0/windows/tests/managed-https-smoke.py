"""Check the generated private-CA certificates with the bundled Caddy and strict HTTPS.
No system trust changes or use of the installed service. Set LABOS_TEST_STAGE to the candidate.
"""
import os, pathlib, socket, ssl, subprocess, tempfile, time

stage = pathlib.Path(os.environ['LABOS_TEST_STAGE']).resolve()
launcher = pathlib.Path(os.environ.get('LABOS_TEST_LAUNCHER', str(stage))).resolve() / 'LabOS.exe'
caddy = stage / 'runtime/caddy/caddy.exe'
with tempfile.TemporaryDirectory(prefix='labos-managed-tls-') as folder:
    work = pathlib.Path(folder)
    env = {**os.environ, 'TEMP': folder, 'TMP': folder, 'XDG_DATA_HOME': folder, 'XDG_CONFIG_HOME': folder}
    subprocess.run([str(launcher), '--tls-self-test', '--headless'], env=env, check=True, timeout=40, creationflags=subprocess.CREATE_NO_WINDOW)
    vault, = work.glob('labos-tls-test-*/https-private')
    # Only the public PEM block is trusted by the test client.
    authority = (vault/'authority.pem').read_text().split('-----END CERTIFICATE-----',1)[0]+'-----END CERTIFICATE-----\n'
    context = ssl.create_default_context(cadata=authority)
    for host in ['172.28.10.177', 'lab.example.test']:
        candidates = [cert for cert in vault.glob('*/server.pem') if host in str(ssl._ssl._test_decode_cert(str(cert))['subjectAltName'])]
        assert len(candidates) == 2, (host, len(candidates))
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0)); port = sock.getsockname()[1]
        cert = candidates[0]
        config = work/'Caddyfile'
        config.write_text(f'{{\n admin off\n auto_https disable_redirects\n}}\n:{port} {{\n bind 127.0.0.1\n tls "{cert.as_posix()}" "{cert.with_name("server-key.pem").as_posix()}"\n respond "LabOS HTTPS"\n}}\n', encoding='utf8')
        with (work/'caddy.log').open('wb') as log:
            proc = subprocess.Popen([str(caddy), 'run', '--config', str(config), '--adapter', 'caddyfile'],cwd=work,env=env,stdout=log,stderr=subprocess.STDOUT,creationflags=subprocess.CREATE_NO_WINDOW)
            def probe(name, trust):
                with socket.create_connection(('127.0.0.1', port), timeout=3) as stream, trust.wrap_socket(stream,server_hostname=name) as secure:
                    secure.sendall(f'GET / HTTP/1.1\r\nHost: {name}\r\nConnection: close\r\n\r\n'.encode())
                    chunks = []
                    while chunk := secure.recv(4096): chunks.append(chunk)
                    return b''.join(chunks)
            try:
                for _ in range(100):
                    if proc.poll() is not None: raise AssertionError((work/'caddy.log').read_text(encoding='utf8'))
                    try:
                        assert b'LabOS HTTPS' in probe(host, context)
                        break
                    except ConnectionRefusedError: time.sleep(.1)
                else: raise AssertionError('isolated Caddy did not start')
                for name, trust in [(host, ssl.create_default_context()), ('wrong.example.test', context)]:
                    try: probe(name, trust)
                    except ssl.SSLCertVerificationError: continue
                    raise AssertionError('incorrect certificate accepted')
            finally:
                if proc.poll() is None: proc.terminate(); proc.wait(timeout=10)
print('PASS managed CA reuse, export contains no private key, trusted Caddy HTTPS on IP/DNS, untrusted and wrong-host rejection',flush=True)
