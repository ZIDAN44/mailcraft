//! A sign-in tied to its TLS connection says so in `KERB_AP_OPTIONS_CBT`, a 32-bit number (MS-KILE
//! 2.2.7 and 3.2.5.8). sspi 0.24 writes it in two bytes: Samba lets that pass, but MIT's Kerberos
//! (FreeIPA's, and most outside Windows) refuses the whole sign-in for it ("Invalid message
//! type"). So sspi's request is opened, that made right, and sealed again with the same key.
//! `picky-krb` is the version sspi is on.

use picky_krb::constants::key_usages::AP_REQ_AUTHENTICATOR;
use picky_krb::crypto::CipherSuite;
use picky_krb::data_types::Authenticator;
use picky_krb::gss_api::KrbMessage;
use picky_krb::messages::ApReq;

/// `KERB_AP_OPTIONS_CBT` (0x4000) as sspi writes it, and as it's read: whole, the lowest first.
const SHORT: [u8; 2] = [0x40, 0];
const WHOLE: [u8; 4] = 0x4000u32.to_le_bytes();
/// `AD-AUTH-DATA-AP-OPTIONS`.
const AP_OPTIONS: [u8; 2] = [0, 0x8f];

/// The request in `token` with the number whole, sealed with the ticket's `key`: as it was, once
/// sspi writes it so itself. `None` if it can't be read.
pub(super) fn whole(token: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    let mut message = KrbMessage::<ApReq>::decode_application_krb_message(token).ok()?;
    let sealed = &mut message.0.krb_msg.0.authenticator.0;
    let cipher = CipherSuite::try_from(sealed.etype.0.0.as_slice()).ok()?.cipher();
    let plain = cipher.decrypt(key, AP_REQ_AUTHENTICATOR, &sealed.cipher.0.0).ok()?;
    let mut said: Authenticator = picky_asn1_der::from_bytes(&plain).ok()?;
    let options = said.0.authorization_data.0.as_mut()?.0.0.iter_mut().find(|d| d.ad_type.0.0 == AP_OPTIONS)?;
    if options.ad_data.0.0 != SHORT {
        return Some(token.to_vec());
    }
    options.ad_data.0.0 = WHOLE.to_vec();
    let plain = picky_asn1_der::to_vec(&said).ok()?;
    sealed.cipher.0.0 = cipher.encrypt(key, AP_REQ_AUTHENTICATOR, &plain).ok()?;
    picky_asn1_der::to_vec(&message).ok()
}

#[cfg(test)]
mod tests {
    use picky_asn1::restricted_string::IA5String;
    use picky_asn1::wrapper::{
        Asn1SequenceOf, BitStringAsn1, ExplicitContextTag0, ExplicitContextTag1, ExplicitContextTag2, ExplicitContextTag3, ExplicitContextTag4,
        ExplicitContextTag5, ExplicitContextTag8, GeneralizedTimeAsn1, IntegerAsn1, OctetStringAsn1, Optional,
    };
    use picky_krb::data_types::{AuthenticatorInner, AuthorizationDataInner, EncryptedData, PrincipalName, Ticket, TicketInner};
    use picky_krb::messages::ApReqInner;

    use super::*;

    const KEY: [u8; 32] = [7; 32];

    fn int(n: &[u8]) -> IntegerAsn1 {
        IntegerAsn1::from(n.to_vec())
    }

    fn encrypted(bytes: Vec<u8>) -> EncryptedData {
        EncryptedData {
            etype: ExplicitContextTag0::from(int(&[18])),
            kvno: Optional::from(None),
            cipher: ExplicitContextTag2::from(OctetStringAsn1::from(bytes)),
        }
    }

    /// A request whose options say `said`, as sspi frames one.
    fn request(said: &[u8]) -> Vec<u8> {
        let word = |w: &str| picky_krb::data_types::KerberosStringAsn1::from(IA5String::from_string(w.into()).unwrap());
        let name = PrincipalName {
            name_type: ExplicitContextTag0::from(int(&[1])),
            name_string: ExplicitContextTag1::from(Asn1SequenceOf::from(vec![word("riley")])),
        };
        let time = picky_asn1::date::GeneralizedTime::new(2026, 12, 23, 1, 2, 3).unwrap();
        let inner = AuthenticatorInner {
            authenticator_vno: ExplicitContextTag0::from(int(&[5])),
            crealm: ExplicitContextTag1::from(word("KRB.TEST")),
            cname: ExplicitContextTag2::from(name.clone()),
            cksum: Optional::from(None),
            cusec: ExplicitContextTag4::from(int(&[1])),
            ctime: ExplicitContextTag5::from(GeneralizedTimeAsn1::from(time)),
            subkey: Optional::from(None),
            seq_number: Optional::from(None),
            authorization_data: Optional::from(Some(ExplicitContextTag8::from(Asn1SequenceOf::from(vec![AuthorizationDataInner {
                ad_type: ExplicitContextTag0::from(int(&AP_OPTIONS)),
                ad_data: ExplicitContextTag1::from(OctetStringAsn1::from(said.to_vec())),
            }])))),
        };
        let plain = picky_asn1_der::to_vec(&Authenticator::from(inner)).unwrap();
        let cipher = CipherSuite::Aes256CtsHmacSha196.cipher();
        let ticket = TicketInner {
            tkt_vno: ExplicitContextTag0::from(int(&[5])),
            realm: ExplicitContextTag1::from(word("KRB.TEST")),
            sname: ExplicitContextTag2::from(name),
            enc_part: ExplicitContextTag3::from(encrypted(vec![9; 40])),
        };
        let asked = ApReq::from(ApReqInner {
            pvno: ExplicitContextTag0::from(int(&[5])),
            msg_type: ExplicitContextTag1::from(int(&[14])),
            ap_options: ExplicitContextTag2::from(BitStringAsn1::from(picky_asn1::bit_string::BitString::with_bytes(vec![0x20, 0, 0, 0]))),
            ticket: ExplicitContextTag3::from(Ticket::from(ticket)),
            authenticator: ExplicitContextTag4::from(encrypted(cipher.encrypt(&KEY, AP_REQ_AUTHENTICATOR, &plain).unwrap())),
        });
        let message = KrbMessage { krb5_oid: picky_asn1_x509::oids::krb5().into(), krb5_token_id: [1, 0], krb_msg: asked };
        picky_asn1_der::to_vec(&picky_krb::gss_api::ApplicationTag0(message)).unwrap()
    }

    fn options(token: &[u8]) -> Vec<u8> {
        let m = KrbMessage::<ApReq>::decode_application_krb_message(token).unwrap();
        let plain = CipherSuite::Aes256CtsHmacSha196.cipher().decrypt(&KEY, AP_REQ_AUTHENTICATOR, &m.0.krb_msg.0.authenticator.0.cipher.0.0).unwrap();
        let said: Authenticator = picky_asn1_der::from_bytes(&plain).unwrap();
        assert_eq!(said.0.ctime.0.0.year(), 2026, "the rest as it was");
        said.0.authorization_data.0.unwrap().0.0[0].ad_data.0.0.clone()
    }

    #[test]
    fn the_options_are_written_whole() {
        let short = request(&SHORT);
        assert_eq!(options(&whole(&short, &KEY).unwrap()), [0, 0x40, 0, 0]);
        // Written right already, it's left as it is.
        let right = request(&WHOLE);
        assert_eq!(whole(&right, &KEY).unwrap(), right);
        // One that can't be read isn't sent.
        assert!(whole(&short, &[8; 32]).is_none());
        assert!(whole(&short[..short.len() - 1], &KEY).is_none());
        assert!(whole(b"", &KEY).is_none());
    }
}
