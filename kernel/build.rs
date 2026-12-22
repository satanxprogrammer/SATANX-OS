use std::{env,fs,path::PathBuf};

fn decode_base64(input:&str)->Result<Vec<u8>,String>{
    fn value(byte:u8)->Result<u8,String>{
        match byte{
            b'A'..=b'Z'=>Ok(byte-b'A'),
            b'a'..=b'z'=>Ok(byte-b'a'+26),
            b'0'..=b'9'=>Ok(byte-b'0'+52),
            b'+'=>Ok(62),b'/'=>Ok(63),
            _=>Err(format!("invalid base64 byte: {byte}")),
        }
    }
    let clean:Vec<u8>=input.bytes().filter(|b|!b.is_ascii_whitespace()).collect();
    if clean.len()%4!=0{return Err("base64 length is not divisible by four".into());}
    let mut output=Vec::with_capacity(clean.len()/4*3);
    for chunk in clean.chunks_exact(4){
        let a=value(chunk[0])? as u32;
        let b=value(chunk[1])? as u32;
        let c=if chunk[2]==b'='{0}else{value(chunk[2])? as u32};
        let d=if chunk[3]==b'='{0}else{value(chunk[3])? as u32};
        let word=(a<<18)|(b<<12)|(c<<6)|d;
        output.push((word>>16) as u8);
        if chunk[2]!=b'='{output.push((word>>8) as u8);}
        if chunk[3]!=b'='{output.push(word as u8);}
    }
    Ok(output)
}

fn main(){
    let source="assets/FiraMono-Regular.ttf.b64";
    println!("cargo:rerun-if-changed={source}");
    let encoded=fs::read_to_string(source).expect("read embedded font base64");
    let bytes=decode_base64(&encoded).expect("decode embedded font");
    let output=PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    fs::write(output.join("FiraMono-Regular.ttf"),bytes).expect("write decoded font");
}
