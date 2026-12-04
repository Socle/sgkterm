#!/bin/sh
# Takes one right or one limit away from what carol may read, or gives them all
# back. Runs inside the FreeIPA test container, for the tests of the core.
# Usage: rights.sh <case>|restore
set -eu
export KRB5CCNAME=/tmp/rights.ccache
trap 'kdestroy -q 2>/dev/null || true' EXIT
echo "$PASSWORD" | kinit admin >/dev/null

# Each of these fails when there is nothing to give back.
restore() {
    ipa permission-mod 'System: Read HBAC Rules' --bindtype=all --excludedattrs= || true
    ipa permission-mod 'System: Read Hostgroups' --bindtype=all || true
    ipa permission-mod 'System: Read Hosts' --excludedattrs= || true
    ipa user-mod carol --setattr=nsSizeLimit= --setattr=nsPagedSizeLimit= || true
    ipa hbacrule-del nobody_reaches_web || true
}

case ${1:-} in
rules-hidden)
    ipa permission-mod 'System: Read HBAC Rules' --bindtype=permission
    ;;
host-keys-hidden)
    # The name must be in lower case, or FreeIPA excludes nothing.
    ipa permission-mod 'System: Read Hosts' --excludedattrs=ipasshpubkey
    ;;
host-groups-hidden)
    ipa permission-mod 'System: Read Hostgroups' --bindtype=permission
    ;;
answers-cut-short)
    ipa user-mod carol --setattr=nsSizeLimit=1 --setattr=nsPagedSizeLimit=1
    ;;
rule-without-user)
    # An enabled rule may simply have no user, for instance once its group is
    # deleted.
    ipa hbacrule-add nobody_reaches_web
    ipa hbacrule-add-host nobody_reaches_web --hostgroups=web
    ipa hbacrule-add-service nobody_reaches_web --hbacsvcs=sshd
    ;;
user-side-hidden)
    ipa permission-mod 'System: Read HBAC Rules' --excludedattrs=memberuser
    ;;
host-side-hidden)
    ipa permission-mod 'System: Read HBAC Rules' --excludedattrs=memberhost
    ;;
restore)
    restore 2>/dev/null
    ;;
*)
    echo "usage: $0 <case>|restore" >&2
    exit 2
    ;;
esac >/dev/null
