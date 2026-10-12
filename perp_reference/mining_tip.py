"""Version 2 mining-tip authorization: an EIP-191 signature over deployment and exact terms."""
from eth_account import Account
from eth_account.messages import encode_defunct
from eth_keys.constants import SECPK1_N
from eth_keys.exceptions import BadSignature
from .mining import keccak, word


def message(chain_id, mine, epoch, tip, payee):
    if len(mine) != 20 or len(payee) != 20:
        raise ValueError('mine and payee are 20-byte addresses')
    return encode_defunct(primitive=keccak(b'PRRP-mine-tip' + word(chain_id) + mine + word(epoch)
                                         + word(tip) + payee))


def digest(chain_id, mine, epoch, tip, payee):
    signed = message(chain_id, mine, epoch, tip, payee)
    return keccak(b'\x19' + signed.version + signed.header + signed.body)


def authorized(chain_id, mine, epoch, tip, payee, recipient, submitter=None, signature=b''):
    if tip == 0 or submitter == recipient:
        return True
    # Match the contract's canonical 65-byte ECDSA encoding, including its low-s rule.
    if len(signature) != 65 or signature[64] not in (27, 28):
        return False
    if not 0 < int.from_bytes(signature[32:64], 'big') <= SECPK1_N // 2:
        return False
    try:
        recovered = Account.recover_message(message(chain_id, mine, epoch, tip, payee), signature=signature)
    except (ValueError, TypeError, BadSignature):
        return False
    return bytes.fromhex(recovered[2:]) == recipient and recipient != bytes(20)
