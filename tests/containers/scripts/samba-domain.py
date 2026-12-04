#!/usr/bin/python3
"""The computers and groups of the test domain.

Computers a discovery lists: MEMBER, which runs an SSH server, WEB01 and more
than a thousand BULK ones, past what a domain gives at once. Those it leaves
out: OLD, disabled; DESK, which runs Windows; SOON, made ahead of its machine.
"""

import secrets

import ldb
from samba.auth import system_session
from samba.param import LoadParm
from samba.samdb import SamDB

# Flags of userAccountControl.
DISABLED = 0x2
NO_PASSWORD = 0x20
WORKSTATION = 0x1000
# The encryption types of Kerberos a computer takes: those of AES alone.
AES = 0x18
BULK = 1100

parameters = LoadParm()
parameters.load_default()
domain = SamDB(session_info=system_session(), lp=parameters)
base = str(domain.domain_dn())


def computer(name, system=None, flags=WORKSTATION | NO_PASSWORD, named=True):
    entry = {
        "dn": f"CN={name},CN=Computers,{base}",
        "objectClass": "computer",
        "sAMAccountName": f"{name}$",
        "userAccountControl": str(flags),
    }
    if named:
        entry["dNSHostName"] = f"{name}.ad.sgkterm.test"
    if system:
        entry["operatingSystem"] = system
    domain.add(entry)
    return entry["dn"]


def append(dn, attribute, value):
    change = ldb.Message(ldb.Dn(domain, dn))
    change[attribute] = ldb.MessageElement(value, ldb.FLAG_MOD_ADD, attribute)
    domain.modify(change)


domain.transaction_start()
member = computer("MEMBER", "Debian GNU/Linux", WORKSTATION)
web = computer("WEB01", "linux-gnu")
computer("OLD", "linux-gnu", WORKSTATION | NO_PASSWORD | DISABLED)
computer("DESK", "Windows 11 Pro")
computer("SOON", named=False)
for rank in range(1, BULK + 1):
    computer(f"BULK{rank:04}", "linux-gnu")
# A comma in a name is escaped in the distinguished name.
for name, account in [("Linux Servers", "linux-servers"), ("Web\\, front", "web-front")]:
    domain.add(
        {
            "dn": f"CN={name},CN=Users,{base}",
            "objectClass": "group",
            "sAMAccountName": account,
            "member": web,
        }
    )
append(member, "msDS-SupportedEncryptionTypes", str(AES))
# The tests reach the member and the directory as "localhost".
append(member, "servicePrincipalName", "host/localhost")
append(f"CN=DC,OU=Domain Controllers,{base}", "servicePrincipalName", "ldap/localhost")
domain.transaction_commit()
# A password gives the account the keys its keytab is made of.
domain.setpassword(
    "(sAMAccountName=MEMBER$)", secrets.token_urlsafe(32), force_change_at_next_login=False
)
