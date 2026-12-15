package com.veqsql;

import com.google.gson.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.nio.file.attribute.BasicFileAttributes;
import java.security.MessageDigest;
import java.sql.*;
import java.util.*;
import java.util.concurrent.*;
import java.math.BigDecimal;

/** One isolated physical JDBC connection. stdin/stdout are the only protocol surface. */
public final class DirectWorker {
    static final class AccessWriterUnavailable extends SQLException {}
    static final Gson JSON=new GsonBuilder().serializeNulls().create();
    static final int ROWS=100000, CELL=100000, MAX_LINE=96*1024*1024;
    static final long BYTES=32L*1024*1024;
    static final ExecutorService EXEC=Executors.newSingleThreadExecutor();
    static final Object GATE=new Object(), OUTPUT=new Object();
    static Connection db;
    static volatile PreparedStatement statement;
    static volatile String active;
    static volatile boolean stopped, uncertain, tx, transactionBroken;
    static boolean access, readOnly;
    // Each JVM owns a separate UCanAccess mirror. Its timestamp-only reload
    // check can miss another process's changes for two seconds (or longer if
    // timestamps are restored). Never return a result from a stale mirror.
    static Path accessFile;
    static String accessOpenRequest;
    static String accessFingerprint;
    static String accessFingerprint() throws Exception {
        BasicFileAttributes before=Files.readAttributes(accessFile,BasicFileAttributes.class);
        if(!before.isRegularFile())throw new IOException("Access file unavailable");
        MessageDigest digest=MessageDigest.getInstance("SHA-256");
        long length=0;
        try(InputStream input=Files.newInputStream(accessFile)){
            byte[] buffer=new byte[131072];
            for(int n;(n=input.read(buffer))!=-1;){
                if(stopped)throw new IOException("Stopped");
                digest.update(buffer,0,n);length+=n;
            }
        }
        BasicFileAttributes after=Files.readAttributes(accessFile,BasicFileAttributes.class);
        if(stopped||length!=before.size()||before.size()!=after.size()||!before.lastModifiedTime().equals(after.lastModifiedTime())||!Objects.equals(before.fileKey(),after.fileKey()))
            throw new IOException("Access file changed during verification");
        return before.size()+":"+before.lastModifiedTime()+":"+String.valueOf(before.fileKey())+":"+HexFormat.of().formatHex(digest.digest());
    }
    static PrintWriter out;
    static String decode(String s){return new String(Base64.getDecoder().decode(s),StandardCharsets.UTF_8);}
    static String encode(String s){return Base64.getEncoder().encodeToString(s.getBytes(StandardCharsets.UTF_8));}
    static void send(String s){synchronized(OUTPUT){out.println(s);out.flush();if(out.checkError())System.exit(2);}}
    static Map<String,Object> cell(String t,String v){Map<String,Object> c=new LinkedHashMap<>();c.put("t",t);if(v!=null)c.put("v",v);return c;}
    static String quote(String s){if(s.isEmpty()||s.indexOf(0)>=0)throw new IllegalArgumentException();return "\""+s.replace("\"","\"\"")+"\"";}
    static String currentOracleSchema()throws SQLException{
        try(Statement s=db.createStatement();ResultSet r=s.executeQuery("SELECT SYS_CONTEXT('USERENV','CURRENT_SCHEMA') FROM DUAL")){
            if(!r.next())throw new SQLException("Schema unavailable");return r.getString(1);
        }
    }
    static void open(String encoded)throws Exception{
        if(db!=null)throw new IllegalStateException();
        JsonObject c=JsonParser.parseString(decode(encoded)).getAsJsonObject();
        access=c.get("kind").getAsString().equals("access");readOnly=c.get("readOnly").getAsBoolean();
        String target=c.get("target").getAsString();
        Properties p=new Properties();
        if(access){
            Path file=Path.of(target).toRealPath();
            if(!Files.isRegularFile(file)||file.toString().contains(";"))throw new IllegalArgumentException();
            accessFile=file;
            String beforeOpen=readOnly?accessFingerprint():null;
            // No creation on an accidental path. Avoid unbounded in-memory HSQLDB mirrors.
            Class.forName("net.ucanaccess.jdbc.UcanaccessDriver");
            p.setProperty("memory","false");p.setProperty("immediatelyReleaseResources","true");
            p.setProperty("openExclusive",Boolean.toString(!readOnly));
            p.setProperty("readOnly",Boolean.toString(readOnly));
            validateAccess(file,!readOnly);
            db=DriverManager.getConnection("jdbc:ucanaccess://"+file,p);
            if(readOnly){
                String afterOpen=accessFingerprint();
                if(!afterOpen.equals(beforeOpen)){
                    try{db.close();}finally{db=null;}
                    throw new SQLException("Access file changed during open");
                }
                accessFingerprint=afterOpen;
                accessOpenRequest=encoded;
            }
            // UCanAccess may silently downgrade a second JVM to read-only.
            // Refuse a requested writable connection before it can execute SQL.
            if(!readOnly && db.isReadOnly()) {
                try { db.close(); } finally { db=null; }
                throw new AccessWriterUnavailable();
            }
        }else{
            Class.forName("oracle.jdbc.OracleDriver");
            if(!target.startsWith("//")||target.contains(";")||target.contains("\n"))throw new IllegalArgumentException();
            p.setProperty("user",c.get("user").getAsString());p.setProperty("password",c.get("password").getAsString());
            p.setProperty("oracle.net.CONNECT_TIMEOUT","20000");p.setProperty("oracle.jdbc.ReadTimeout","0");
            db=DriverManager.getConnection("jdbc:oracle:thin:@"+target,p);
            try(Statement s=db.createStatement()){
                for(String setting:new String[]{"NLS_CALENDAR='GREGORIAN'","NLS_NUMERIC_CHARACTERS='.,'","NLS_DATE_FORMAT='YYYY-MM-DD HH24:MI:SS'","NLS_TIMESTAMP_FORMAT='YYYY-MM-DD HH24:MI:SS.FF9'"})s.execute("ALTER SESSION SET "+setting);
            }
            if(c.has("defaultSchema")&&!c.get("defaultSchema").isJsonNull()){
                String schema=c.get("defaultSchema").getAsString();
                if(schema.isEmpty()||schema.codePointCount(0,schema.length())>128||schema.codePoints().anyMatch(Character::isISOControl))throw new SQLException("Invalid schema");
                try(PreparedStatement check=db.prepareStatement("SELECT COUNT(*) FROM ALL_USERS WHERE USERNAME=?")){
                    check.setString(1,schema);try(ResultSet result=check.executeQuery()){if(!result.next()||result.getLong(1)!=1)throw new SQLException("Schema unavailable");}
                }
                try(Statement set=db.createStatement()){set.execute("ALTER SESSION SET CURRENT_SCHEMA = "+quote(schema));}
            }
        }
        db.setReadOnly(readOnly);db.setAutoCommit(true);
        uncertain=false;tx=false;transactionBroken=false;
    }
    static void validateAccess(Path file,boolean writable)throws Exception{
        // Access data macros would be silently ignored by UCanAccess; never update such a file.
        try(var d=new shaded.io.github.spannm.jackcess.DatabaseBuilder(file.toFile()).withReadOnly(true).open()){
            String password=d.getDatabasePassword();if(password!=null&&!password.isEmpty())throw new SQLException("Password protected files unsupported");
            for(var meta:d.newTableMetaDataIterable())if(meta.isLinked())throw new SQLException("Linked tables unsupported");
            if(!writable)return;
            for(String name:d.getSystemTableNames())if(name.toLowerCase(Locale.ROOT).contains("datamacro")||name.equalsIgnoreCase("MSysResources")){
                var table=d.getSystemTable(name);if(table!=null&&table.getRowCount()>0)throw new SQLException("Data macros unsupported");
            }
            var objects=d.getSystemTable("MSysObjects");
            if(objects==null)throw new SQLException("Cannot verify Access objects");
            for(var row:objects){String name=String.valueOf(row.get("Name"));int type=((Number)row.get("Type")).intValue();if(type<0&&!name.startsWith("MSys")&&!name.startsWith("~"))throw new SQLException("Embedded application objects unsupported for writes");}
        }
    }
    static void bind(PreparedStatement s,String[] p,int offset)throws Exception{
        for(int i=offset;i<p.length;i++){
            bindOne(s,p[i],i-offset+1);
        }
    }
    static void bindOne(PreparedStatement s,String encoded,int n)throws Exception{
        String[] a=encoded.split(":",2);if(a.length!=2)throw new IllegalArgumentException();String v=decode(a[1]);
        switch(a[0]){case "N"->s.setNull(n,Types.NULL);case "T"->s.setBoolean(n,v.equals("1"));case "I"->s.setInt(n,Integer.parseInt(v));case "L"->s.setLong(n,Long.parseLong(v));case "F"->{double f=Double.parseDouble(v);if(!Double.isFinite(f))throw new IllegalArgumentException();s.setDouble(n,f);}case "S"->s.setString(n,v);default->throw new IllegalArgumentException();}
    }
    record RoutineArgument(String name,String direction,String type,boolean defaulted) {}
    record RoutineCall(String name,List<String> arguments,List<RoutineArgument> metadata) {}

    // Only an unambiguous ordinary CALL is rewritten. Anything else continues
    // through the existing prepared-statement path; user SQL is never interpolated.
    static RoutineCall routineCall(String sql)throws Exception{
        String identifier="(?:[A-Z][A-Z0-9_$#]*|\"(?:[^\"]|\"\")+\")";
        var match=java.util.regex.Pattern.compile("(?is)^\\s*CALL\\s+("+identifier+"(?:\\s*\\.\\s*"+identifier+"){0,2})\\s*\\((.*)\\)\\s*;?\\s*$").matcher(sql);
        if(!match.matches())return null;
        String name=match.group(1),body=match.group(2);List<String> args=splitRoutineArguments(body);
        if(args==null)return null;
        String[] parts=routineNameParts(name);String schema=currentOracleSchema();
        if(schema==null||schema.isEmpty())throw new SQLException("Schema unavailable");
        String owner=parts.length==1?schema:parts[0], object=parts[parts.length-1];
        String pkg=parts.length==3?parts[1]:null;
        String query="SELECT owner, package_name, subprogram_id, argument_name, position, in_out, data_type, defaulted FROM all_arguments WHERE object_name=? AND data_level=0 AND position>0 AND ((owner=? AND NVL(package_name,'-')=NVL(?,'-')) OR (? IS NOT NULL AND owner=? AND package_name=?)) ORDER BY owner, package_name, subprogram_id, sequence";
        Map<String,List<RoutineArgument>> candidates=new LinkedHashMap<>();
        try(PreparedStatement m=db.prepareStatement(query)){
            statement=m;if(stopped)throw new SQLException("Stopped");
            m.setString(1,object);m.setString(2,owner);m.setString(3,pkg);
            String alternative=parts.length==2?parts[0]:null;
            m.setString(4,alternative);m.setString(5,schema);m.setString(6,alternative);
            try(ResultSet r=m.executeQuery()){
                while(r.next()){
                    String key=r.getString(1)+"/"+r.getString(2)+"/"+r.getInt(3);
                    List<RoutineArgument> a=candidates.computeIfAbsent(key,k->new ArrayList<>());
                    if(r.getInt(5)!=a.size()+1)throw new SQLException("Unsupported routine metadata");
                    a.add(new RoutineArgument(r.getString(4),r.getString(6),r.getString(7),"Y".equals(r.getString(8))));
                    if(a.size()>1024||candidates.size()>128)throw new SQLException("Routine metadata limit");
                }
            }
        }finally{statement=null;}
        List<List<RoutineArgument>> matching=candidates.values().stream().filter(v->v.size()>=args.size() && v.subList(args.size(),v.size()).stream().allMatch(a->a.defaulted()&&!a.direction().contains("OUT"))).toList();
        if(matching.isEmpty())return null;
        if(matching.size()!=1){
            if(matching.stream().allMatch(v->v.stream().noneMatch(a->a.direction().contains("OUT"))))return null;
            throw new SQLException("Ambiguous procedure signature");
        }
        List<RoutineArgument> meta=matching.get(0);
        if(meta.stream().noneMatch(a->a.direction().contains("OUT")))return null;
        return new RoutineCall(name,args,meta);
    }
    static String[] routineNameParts(String name){
        List<String> parts=new ArrayList<>();int i=0;
        while(i<name.length()){
            while(i<name.length()&&Character.isWhitespace(name.charAt(i)))i++;
            StringBuilder part=new StringBuilder();boolean quoted=name.charAt(i)=='"';
            if(quoted){i++;while(i<name.length()){char c=name.charAt(i++);if(c=='"'){if(i<name.length()&&name.charAt(i)=='"'){part.append('"');i++;}else break;}else part.append(c);}}
            else while(i<name.length()&&name.charAt(i)!='.'&&!Character.isWhitespace(name.charAt(i)))part.append(name.charAt(i++));
            parts.add(quoted?part.toString():part.toString().toUpperCase(Locale.ROOT));
            while(i<name.length()&&Character.isWhitespace(name.charAt(i)))i++;if(i<name.length()&&name.charAt(i)=='.')i++;
        }
        return parts.toArray(String[]::new);
    }
    static List<String> splitRoutineArguments(String body){
        if(body.trim().isEmpty())return new ArrayList<>();
        List<String> result=new ArrayList<>();int depth=0,start=0;boolean quoted=false,identifier=false;
        for(int i=0;i<body.length();i++){
            char c=body.charAt(i);
            if(identifier){if(c=='"'){if(i+1<body.length()&&body.charAt(i+1)=='"')i++;else identifier=false;}continue;}
            if(c=='\''){if(quoted&&i+1<body.length()&&body.charAt(i+1)=='\''){i++;continue;}quoted=!quoted;continue;}
            if(quoted)continue;
            if(c=='"'){identifier=true;continue;}
            if((c=='-'&&i+1<body.length()&&body.charAt(i+1)=='-')||(c=='/'&&i+1<body.length()&&body.charAt(i+1)=='*'))return null;
            if(c=='(')depth++;else if(c==')'){if(--depth<0)return null;}
            else if(c==','&&depth==0){result.add(body.substring(start,i));start=i+1;}
        }
        if(quoted||identifier||depth!=0)return null;result.add(body.substring(start));return result;
    }
    static int bindMarkers(String expression){
        int count=0;boolean quoted=false,identifier=false;
        for(int i=0;i<expression.length();i++){
            char c=expression.charAt(i);
            if(identifier){if(c=='"'){if(i+1<expression.length()&&expression.charAt(i+1)=='"')i++;else identifier=false;}continue;}
            if(c=='\''){if(quoted&&i+1<expression.length()&&expression.charAt(i+1)=='\''){i++;continue;}quoted=!quoted;}
            else if(!quoted&&c=='"')identifier=true;
            else if(!quoted&&c=='?')count++;
        }
        return count;
    }
    static int outputType(String type)throws SQLException{
        if(type==null)throw new SQLException("Unknown output type");
        return switch(type){
            case "NUMBER","INTEGER","PLS_INTEGER","BINARY_INTEGER" -> Types.NUMERIC;
            case "VARCHAR2","CHAR","NVARCHAR2","NCHAR" -> Types.VARCHAR;
            case "DATE" -> Types.TIMESTAMP;
            case "TIMESTAMP" -> Types.TIMESTAMP;
            case "REF CURSOR" -> Types.REF_CURSOR;
            default -> throw new SQLException("Unsupported output type");
        };
    }
    static Map<String,Object> callableValue(CallableStatement call,int index,int type)throws Exception{
        Object value=call.getObject(index);if(value==null)return cell("null",null);
        if(type==Types.NUMERIC){BigDecimal n=call.getBigDecimal(index);String v=n.toPlainString();try{return cell("integer",n.toBigIntegerExact().toString());}catch(ArithmeticException ignored){return cell("decimal",v);}}
        if(type==Types.TIMESTAMP){Timestamp t=call.getTimestamp(index);return cell("text",t.toLocalDateTime().toString().replace('T',' '));}
        String text=call.getString(index);if(text.codePointCount(0,text.length())>CELL)text=text.substring(0,text.offsetByCodePoints(0,CELL))+"…(切り詰め)";
        return cell("text",text);
    }
    static String transactionMarker(boolean create)throws Exception{
        try(CallableStatement s=db.prepareCall("BEGIN ? := DBMS_TRANSACTION.LOCAL_TRANSACTION_ID("+(create?"TRUE":"FALSE")+"); END;")){
            statement=s;if(stopped)throw new SQLException("Stopped");s.registerOutParameter(1,Types.VARCHAR);s.execute();return s.getString(1);
        }finally{statement=null;}
    }
    static void checkTransactionMarker(String before)throws Exception{
        if(before!=null&&!before.equals(transactionMarker(false))){transactionBroken=true;throw new SQLException("Procedure changed transaction state");}
    }
    static String executeRoutine(String sql,String[] p,String id)throws Exception{
        RoutineCall plan=routineCall(sql);
        String transaction=tx?transactionMarker(true):null;
        if(tx&&transaction==null)throw new SQLException("Transaction identity unavailable");
        if(plan==null){
            try(PreparedStatement s=db.prepareStatement(sql)){statement=s;bind(s,p,4);if(stopped)throw new SQLException("Stopped");s.executeUpdate();}
            finally{statement=null;}
            checkTransactionMarker(transaction);
            return JSON.toJson(Map.of("chunks",0,"truncated",false));
        }
        List<String> expression=new ArrayList<>(plan.arguments());
        for(int i=0;i<expression.size();i++)if(plan.metadata().get(i).direction().contains("OUT")){
            String arg=expression.get(i).trim();if(!arg.equals("?")&&!arg.equalsIgnoreCase("NULL"))throw new SQLException("OUT argument requires a placeholder or NULL");
            expression.set(i,"?");
        }
        try(CallableStatement s=db.prepareCall("{call "+plan.name()+"("+String.join(",",expression)+")}")){
            statement=s;int bind=4,jdbc=1;List<Integer> outputIndexes=new ArrayList<>(),outputTypes=new ArrayList<>();List<String> names=new ArrayList<>();
            for(int i=0;i<expression.size();i++){
                RoutineArgument meta=plan.metadata().get(i);String original=plan.arguments().get(i).trim();
                if(meta.direction().contains("OUT")){
                    int type=outputType(meta.type());
                    if(original.equals("?")){if(bind>=p.length)throw new SQLException("Missing argument");if(meta.direction().equals("IN/OUT"))bindOne(s,p[bind],jdbc);bind++;}
                    else if(meta.direction().equals("IN/OUT"))s.setNull(jdbc,type);
                    s.registerOutParameter(jdbc,type);outputIndexes.add(jdbc);outputTypes.add(type);names.add(meta.name()==null?"OUT_"+(i+1):meta.name());jdbc++;
                }else{
                    int count=bindMarkers(original);for(int n=0;n<count;n++){if(bind>=p.length)throw new SQLException("Missing argument");bindOne(s,p[bind++],jdbc++);}
                }
            }
            if(bind!=p.length)throw new SQLException("Unexpected argument");
            if(outputTypes.contains(Types.REF_CURSOR)&&outputTypes.size()!=1)throw new SQLException("Multiple cursor outputs unsupported");
            if(stopped)throw new SQLException("Stopped");s.execute();
            if(outputTypes.size()==1&&outputTypes.get(0)==Types.REF_CURSOR){
                Object cursor=s.getObject(outputIndexes.get(0));checkTransactionMarker(transaction);statement=s;
                if(cursor==null){boolean truncated=Integer.parseInt(p[3])==0;chunk(id,0,names,List.of(),truncated?List.of():List.of(List.of(cell("null",null))),false);return JSON.toJson(Map.of("chunks",1,"truncated",truncated));}
                if(!(cursor instanceof ResultSet))throw new SQLException("Invalid cursor output");
                try(ResultSet r=(ResultSet)cursor){return rows(r,id,Math.min(ROWS,Integer.parseInt(p[3])),false);}
            }
            List<Object> row=new ArrayList<>();for(int i=0;i<outputIndexes.size();i++)row.add(callableValue(s,outputIndexes.get(i),outputTypes.get(i)));
            checkTransactionMarker(transaction);
            int max=Math.min(ROWS,Integer.parseInt(p[3]));boolean truncated=max==0;
            chunk(id,0,names,List.of(),truncated?List.of():List.of(row),false);
            return JSON.toJson(Map.of("chunks",1,"truncated",truncated));
        }finally{statement=null;}
    }
    static String type(ResultSetMetaData m,int i)throws Exception{
        return switch(m.getColumnType(i)){
            case Types.BOOLEAN,Types.BIT,Types.TINYINT,Types.SMALLINT,Types.INTEGER,Types.BIGINT->"integer";
            case Types.FLOAT,Types.REAL,Types.DOUBLE->"real";
            case Types.NUMERIC,Types.DECIMAL->m.getScale(i)==0&&m.getPrecision(i)>0&&m.getPrecision(i)<=18?"integer":"decimal";
            case Types.CHAR,Types.VARCHAR,Types.LONGVARCHAR,Types.NCHAR,Types.NVARCHAR,Types.LONGNVARCHAR,Types.CLOB,Types.NCLOB->"text";
            case Types.DATE,Types.TIMESTAMP->"datetime";
            case Types.BINARY,Types.VARBINARY,Types.LONGVARBINARY,Types.BLOB->"binary";
            default->throw new SQLException("Unverified type");
        };
    }
    static Map<String,Object> value(ResultSet r,int i,String kind,boolean stage)throws Exception{
        Object obj=r.getObject(i);if(obj==null)return cell("null",null);
        switch(kind){
            case "integer":
                if(obj instanceof Boolean b)return stage?cell("integer",b?"1":"0"):cell("bool",Boolean.toString(b));
                long n=r.getLong(i);return cell("integer",Long.toString(n));
            case "decimal":return cell("decimal",r.getBigDecimal(i).toPlainString());
            case "real":double f=r.getDouble(i);if(!Double.isFinite(f))throw new SQLException();return stage?cell("real",Double.toString(f)):cell("float",Double.toString(f));
            case "binary":
                try(InputStream in=r.getBinaryStream(i)){byte[] b=in.readNBytes(1000001);if(b.length>1000000)throw new SQLException("Cell size limit");return stage?cell("binary",Base64.getEncoder().encodeToString(b)):cell("binary",Integer.toString(b.length));}
            default:
                String v;
                if(kind.equals("datetime")){Timestamp ts=r.getTimestamp(i);var dt=ts.toLocalDateTime();if(dt.getYear()<1||dt.getYear()>9999)throw new SQLException("Date range");v=dt.format(java.time.format.DateTimeFormatter.ofPattern("uuuu-MM-dd HH:mm:ss"));if(dt.getNano()!=0)v+="."+String.format(Locale.ROOT,"%09d",dt.getNano()).replaceFirst("0+$","");}
                else try(Reader reader=r.getCharacterStream(i)){
                    StringBuilder b=new StringBuilder();char[] buf=new char[4096];int count,limit=stage?1000000:200002;
                    while((count=reader.read(buf,0,Math.min(buf.length,limit+1-b.length())))>0){b.append(buf,0,count);if(b.length()>limit)break;}
                    v=b.toString();if(stage&&v.length()>limit)throw new SQLException("Cell size limit");
                }
                if(!stage&&v.codePointCount(0,v.length())>CELL){v=v.substring(0,v.offsetByCodePoints(0,CELL))+"…(切り詰め)";}
                return cell("text",v);
        }
    }
    static String rows(ResultSet r,String id,int max,boolean stage)throws Exception{
        var m=r.getMetaData();int width=m.getColumnCount();if(width<1||width>1024)throw new SQLException();
        List<String> names=new ArrayList<>(),types=new ArrayList<>();
        for(int i=1;i<=width;i++){names.add(m.getColumnLabel(i));types.add(type(m,i));}
        List<Object> rows=new ArrayList<>();long bytes=0,chunkBytes=0;int count=0,chunks=0;boolean truncated=false;
        while(r.next()){
            if(stopped)throw new SQLException();
            if(count>=max){if(stage)throw new SQLException("Stage row limit");truncated=true;break;}
            List<Object> row=new ArrayList<>();for(int i=1;i<=width;i++)row.add(value(r,i,types.get(i-1),stage));
            long size=JSON.toJson(row).getBytes(StandardCharsets.UTF_8).length+(long)width*64;
            if(size>1000000*2L||bytes+size>(stage?64L*1024*1024:BYTES)){if(stage)throw new SQLException("Stage capacity limit");truncated=true;break;}
            bytes+=size;chunkBytes+=size;rows.add(row);count++;
            if(rows.size()>=256||chunkBytes>=256*1024){chunk(id,chunks++,names,types,rows,stage);rows.clear();chunkBytes=0;}
        }
        if(!rows.isEmpty()||chunks==0)chunk(id,chunks++,names,types,rows,stage);
        return JSON.toJson(Map.of("chunks",chunks,"truncated",truncated));
    }
    static void chunk(String id,int n,List<String> names,List<String> types,List<Object> rows,boolean stage){
        Map<String,Object> c=new LinkedHashMap<>();c.put("columns",names);c.put("rows",rows);if(!stage)c.put("truncated",false);if(stage)c.put("affinities",types);
        send((stage?"STAGE_CHUNK":"CHUNK")+"\t"+id+"\t"+n+"\t"+encode(JSON.toJson(c)));
    }
    static String metadata(String kind)throws Exception{
        if(kind.equals("DirectIndexes"))return accessIndexes();
        DatabaseMetaData m=db.getMetaData();List<Object> rows=new ArrayList<>();
        String schema=access?null:currentOracleSchema();
        try(ResultSet tables=m.getTables(null,schema,"%",new String[]{"TABLE","VIEW"})){
            while(tables.next()){
                String owner=tables.getString("TABLE_SCHEM"),table=tables.getString("TABLE_NAME"),type=tables.getString("TABLE_TYPE");
                if(table.startsWith("MSys")||table.startsWith("~"))continue;
                if(!access&&(owner==null||owner.contains(".")||table.contains(".")))throw new SQLException("Catalog identifier unsupported");
                String full=access?table:owner+"."+table;
                if(kind.equals("DirectTables")){rows.add(List.of(cell("text",full),cell("text",type)));}
                else{
                    Map<String,Integer> pk=new HashMap<>();
                    try(ResultSet keys=m.getPrimaryKeys(null,owner,table)){while(keys.next())pk.put(keys.getString("COLUMN_NAME"),keys.getInt("KEY_SEQ"));}
                    try(ResultSet cols=m.getColumns(null,owner,table,"%")){
                        while(cols.next())rows.add(List.of(cell("text",full),cell("text",cols.getString("COLUMN_NAME")),cell("text",cols.getString("TYPE_NAME")),cell("text",cols.getString("ORDINAL_POSITION")),cell("text",Integer.toString(pk.getOrDefault(cols.getString("COLUMN_NAME"),0))),cell("text",Boolean.toString("YES".equals(cols.getString("IS_AUTOINCREMENT")))),cell("text",Boolean.toString("YES".equals(cols.getString("IS_GENERATEDCOLUMN"))))));
                    }
                }
                if(rows.size()>100000||stopped)throw new SQLException("Catalog limit");
            }
        }
        String s=JSON.toJson(Map.of("columns",kind.equals("DirectTables")?List.of("table","type"):List.of("table","column","type","ordinal","pk","auto","generated"),"rows",rows,"truncated",false));
        if(s.length()>8*1024*1024)throw new SQLException("Catalog capacity limit");return s;
    }
    static String accessIndexes() throws Exception {
        if (!access) throw new SQLException("Access catalog only");
        var database=((net.ucanaccess.jdbc.UcanaccessConnection)db).getDbIO();
        List<Object> rows=new ArrayList<>();
        for (String name:database.getTableNames()) {
            if(stopped)throw new SQLException("Catalog canceled");
            if(name.startsWith("MSys")||name.startsWith("~"))continue;
            for (var index:database.getTable(name).getIndexes()) {
                if (index.isPrimaryKey()) continue;
                int ordinal=0;
                for (var column:index.getColumns()) {
                    if (stopped || rows.size()>=100000)throw new SQLException("Catalog limit");
                    rows.add(List.of(cell("text",name),cell("text",index.getName()),cell("text",column.getName()),cell("text",Integer.toString(++ordinal))));
                }
            }
        }
        String result=JSON.toJson(Map.of("columns",List.of("table","index","column","position"),"rows",rows,"truncated",false));
        if(result.length()>8*1024*1024)throw new SQLException("Catalog capacity limit");
        return result;
    }
    static void execute(String[] p){
        String id=p[1];boolean stage=p[0].startsWith("STAGE_");
        try{
            String result;
            String beforeRead=null;
            if(access && readOnly){
                String current=accessFingerprint();
                if(!current.equals(accessFingerprint)){
                    if(tx)throw new SQLException("Access file changed during transaction");
                    db.close();db=null;open(accessOpenRequest);
                    current=accessFingerprint;
                }
                beforeRead=current;
            }
            boolean scope=readOnly&&!access&&!tx;
            if(scope){db.setAutoCommit(false);try(Statement s=db.createStatement()){s.execute("SET TRANSACTION READ ONLY");}}
            if(p[0].equals("METADATA")){result=metadata(p[2]);}
            else{
                String sql;
                if(stage){
                    if(p[0].equals("STAGE_ACCESS")){String table=decode(p[2]);if(!access||table.contains("[")||table.contains("]"))throw new IllegalArgumentException();sql="SELECT * FROM ["+table+"]";}
                    else{if(access)throw new IllegalArgumentException();String[] parts=JSON.fromJson(decode(p[2]),String[].class);if(parts.length<1||parts.length>2)throw new IllegalArgumentException();sql="SELECT * FROM "+String.join(".",Arrays.stream(parts).map(DirectWorker::quote).toList());}
                }else sql=decode(p[2]);
                // Core owns SQL policy. Driver also receives the read-only flag for DB-side support.
                if(p[0].equals("CALL2")){
                    if(access||readOnly)throw new SQLException("Read only");
                    result=executeRoutine(sql,p,id);
                }else try(PreparedStatement s=db.prepareStatement(sql)){
                    statement=s;s.setFetchSize(256);
                    boolean query=p[0].equals("QUERY2")||p[0].equals("QUERY")||stage;
                    if(!stage)bind(s,p,p[0].equals("QUERY2")?4:3);
                    if(query){try(ResultSet r=s.executeQuery()){result=rows(r,id,stage?ROWS:Math.min(ROWS,Integer.parseInt(p[3])),stage);}}
                    else{if(readOnly)throw new SQLException("Read only");long changed;if(!access&&sql.matches("(?is)^EXPLAIN PLAN SET STATEMENT_ID = 'VQPLAN_[0-9A-F]{16}' FOR (?:SELECT|WITH)\\b.*")){s.execute();changed=0;}else changed=s.executeUpdate();if(changed<0)throw new SQLException("Unknown affected rows");result=Long.toString(changed);}
                }finally{statement=null;}
            }
            if(scope){db.rollback();db.setAutoCommit(true);}
            if(access && readOnly && !accessFingerprint().equals(beforeRead))throw new SQLException("Access file changed during query");
            synchronized(GATE){if(stopped){uncertain=true;send("RESULT\t"+id+"\tUNKNOWN");}else send("RESULT\t"+id+"\tOK\t"+encode(result));active=null;}
        }catch(Throwable e){synchronized(GATE){
            uncertain=true;statement=null;
            String diagnostic="";
            if(!stopped && e instanceof SQLException failure){
                String state=failure.getSQLState();
                if(state!=null && state.matches("[A-Z0-9]{5}")){
                    diagnostic="\t"+state;
                    int code=failure.getErrorCode();
                    if(!access && code>0 && code<=99999)diagnostic+="/ORA-"+String.format(java.util.Locale.ROOT,"%05d",code);
                }
            }
            send("RESULT\t"+id+"\t"+(stopped?"UNKNOWN":"ERROR_UNKNOWN"+diagnostic));active=null;
        }}
    }
    static void transaction(String op){
        synchronized(GATE){if(active!=null){send(op+"\tBUSY");return;}if(db==null||(op.equals("BEGIN")&&(tx||uncertain))||(op.equals("COMMIT")&&(!tx||uncertain))||(op.equals("ROLLBACK")&&(!tx||transactionBroken))){send(op+"\tINVALID_STATE");return;}active="control";send(op+"\tSTARTED");}
        EXEC.execute(()->{try{
            if(op.equals("BEGIN")){db.setAutoCommit(false);if(readOnly&&!access)try(Statement s=db.createStatement()){s.execute("SET TRANSACTION READ ONLY");}tx=true;}
            else{if(op.equals("COMMIT")&&!readOnly)db.commit();else db.rollback();db.setAutoCommit(true);tx=false;}
            synchronized(GATE){uncertain=false;active=null;send(op+"\tOK");}
        }catch(Throwable e){synchronized(GATE){uncertain=true;active=null;send(op+"\tERROR_UNKNOWN");}}});
    }
    static String readLine(BufferedReader r)throws IOException{
        StringBuilder b=new StringBuilder();int c;while((c=r.read())!=-1&&c!='\n'){if(b.length()>=MAX_LINE)throw new IOException("Request limit");b.append((char)c);}if(c==-1&&b.isEmpty())return null;return b.toString().replaceFirst("\\r$","");
    }
    public static void main(String[] args)throws Exception{
        out=new PrintWriter(new OutputStreamWriter(System.out,StandardCharsets.UTF_8));
        // Keep library diagnostics off the framed protocol and never print connection exceptions.
        System.setOut(new PrintStream(OutputStream.nullOutputStream()));
        try(BufferedReader r=new BufferedReader(new InputStreamReader(System.in,StandardCharsets.UTF_8))){String line;while((line=readLine(r))!=null){
            String[] p=line.split("\t",-1);String op=p[0];
            if(op.equals("OPEN")){try{open(p[1]);send("OPEN\tOK");}catch(AccessWriterUnavailable e){send("OPEN\tERROR\tACCESS_WRITER_UNAVAILABLE");}catch(Throwable e){send("OPEN\tERROR");}continue;}
            if(op.equals("STOP")){
                synchronized(GATE){if(active!=null&&active.equals(p[1])){stopped=true;send("STOP\t"+p[1]+"\tREQUESTED");PreparedStatement s=statement;if(s!=null){Thread t=new Thread(()->{try{s.cancel();}catch(Throwable e){send("CANCEL\t"+p[1]+"\tFAILED");}});t.setDaemon(true);t.start();}}else send("STOP\t"+p[1]+"\tNOT_RUNNING");}continue;
            }
            if(op.equals("QUIT")||op.equals("DISCARD")){
                synchronized(GATE){if(active!=null){send(op+"\tBUSY");continue;}if(op.equals("QUIT")&&(tx||uncertain)){send("QUIT\tSTATE_UNKNOWN");continue;}}
                try{if(db!=null){if(!db.getAutoCommit())db.rollback();db.close();db=null;}tx=false;uncertain=false;transactionBroken=false;send(op.equals("QUIT")?"CLOSE\tOK":"DISCARD\tCLOSED_OUTCOME_UNKNOWN");}catch(Throwable e){send(op+"\tERROR_UNKNOWN");}if(op.equals("QUIT"))break;else continue;
            }
            if(List.of("BEGIN","COMMIT","ROLLBACK").contains(op)){transaction(op);continue;}
            if(List.of("QUERY2","MUTATE","CALL2","METADATA","STAGE_ACCESS","STAGE_ORACLE").contains(op)&&p.length>=3){
                synchronized(GATE){if(db==null){send("EXEC\t"+p[1]+"\tDISCONNECTED");continue;}if(active!=null){send("EXEC\t"+p[1]+"\tBUSY");continue;}if(uncertain){send("EXEC\t"+p[1]+"\tSTATE_UNKNOWN");continue;}active=p[1];stopped=false;send("EXEC\t"+p[1]+"\tSTARTED");}EXEC.execute(()->execute(p));
            }else throw new IOException("Invalid protocol");
        }}finally{EXEC.shutdownNow();if(db!=null)try{if(!db.getAutoCommit())db.rollback();db.close();}catch(Throwable e){}System.exit(0);}
    }
}
