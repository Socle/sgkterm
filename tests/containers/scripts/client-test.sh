#!/bin/sh
# Runs in a client on the test network and checks what later work relies on.
set -eu

realm=SGKTERM.TEST
bastion=bastion.sgkterm.test
inner=inner.sgkterm.test
el9=el9.sgkterm.test
el8=el8.sgkterm.test

# A configuration file, so that the options also apply to the jump connection.
cat >/tmp/ssh_config <<CONFIG
Host *
    Port 2222
    BatchMode yes
    ConnectTimeout 5
    StrictHostKeyChecking yes
    UserKnownHostsFile /shared/bastion.known_hosts /shared/inner.known_hosts /shared/el9.known_hosts /shared/el8.known_hosts
    PreferredAuthentications gssapi-with-mic
    GSSAPIAuthentication yes
CONFIG
remote() { ssh -F /tmp/ssh_config "$@"; }

failures=0
report() {
    if [ "$1" -eq 0 ]; then
        echo "ok: $2"
    else
        echo "FAILED: $2" >&2
        sed 's/^/    /' /tmp/output >&2
        failures=$((failures + 1))
    fi
}
# expect_success <description> <command...>
expect_success() {
    description=$1
    shift
    status=0
    "$@" >/tmp/output 2>&1 || status=$?
    report "$status" "$description"
}
# expect_failure <description> <text expected in the output> <command...>
expect_failure() {
    description=$1
    expected=$2
    shift 2
    status=1
    if ! "$@" >/tmp/output 2>&1 && grep -q -- "$expected" /tmp/output; then
        status=0
    fi
    report "$status" "$description"
}
login() { echo "$2" | kinit -f -r 7d "$1@$realm"; }

kdestroy -q 2>/dev/null || true
expect_failure "no ticket, no session" "Permission denied" remote "alice@$bastion" true
expect_success "alice obtains a ticket" login alice "$ALICE_PASSWORD"
expect_success "the ticket is forwardable and renewable" sh -c "klist -f | grep -q 'Flags: .*F.*R'"
expect_success "a ticket opens a session" remote "alice@$bastion" true
expect_failure "without delegation the server holds no ticket" "no-ticket" \
    remote "alice@$bastion" 'klist -s || { echo no-ticket; exit 1; }'
expect_success "with delegation the server holds alice's ticket" sh -c \
    "ssh -F /tmp/ssh_config -o GSSAPIDelegateCredentials=yes alice@$bastion klist | grep -q 'Default principal: alice@$realm'"
expect_failure "the inner server is out of direct reach" "Could not resolve hostname" remote "alice@$inner" true
expect_success "the inner server is reached through the bastion" sh -c \
    "[ \"\$(ssh -F /tmp/ssh_config -J alice@$bastion alice@$inner uname -n)\" = $inner ]"
expect_success "the Enterprise Linux server opens a session" remote "alice@$el9" true
expect_success "it runs the OpenSSH 9 series" sh -c \
    "ssh -F /tmp/ssh_config alice@$el9 'ssh -V 2>&1' | grep -q '^OpenSSH_9'"
expect_success "with delegation that server holds alice's ticket too" sh -c \
    "ssh -F /tmp/ssh_config -o GSSAPIDelegateCredentials=yes alice@$el9 klist | grep -q 'principal: alice@$realm'"
expect_success "the Enterprise Linux 8 server opens a session" remote "alice@$el8" true
expect_success "it runs the OpenSSH 8 series" sh -c \
    "ssh -F /tmp/ssh_config alice@$el8 'ssh -V 2>&1' | grep -q '^OpenSSH_8'"
kdestroy -q
expect_success "bob obtains a ticket" login bob "$BOB_PASSWORD"
expect_failure "bob's ticket does not open alice's account" "Permission denied" \
    remote "alice@$bastion" true

[ "$failures" -eq 0 ] || { echo "$failures check(s) failed" >&2; exit 1; }
